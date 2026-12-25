#include <dispatch/dispatch.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <uuid/uuid.h>
#include <xpc/xpc.h>
#ifdef CLANKERD_CROSS
#include "vmnet-abi.h"
#else
#include <vmnet/vmnet.h>
#endif

#define CLANKERD_VMNET_TIMEOUT_NS (15ull * NSEC_PER_SEC)
#define CLANKERD_VMNET_STOP_OK 0
#define CLANKERD_VMNET_STOP_TIMEOUT 1
#define CLANKERD_VMNET_STOP_ERROR 2

typedef void (*clankerd_vmnet_stop_callback)(void* context, int success);

typedef struct {
  interface_ref interface;
  dispatch_queue_t queue;
  size_t max_packet;
} clankerd_interface;

static void set_string(xpc_object_t desc, const char* key, const char* value) {
  if (value) xpc_dictionary_set_string(desc, key, value);
}
int clankerd_vmnet_stop(clankerd_interface* handle, void* callback_context,
                        clankerd_vmnet_stop_callback callback) {
  vmnet_interface_set_event_callback(handle->interface, VMNET_INTERFACE_PACKETS_AVAILABLE, NULL, NULL);
  dispatch_sync(handle->queue, ^{
                });
  dispatch_semaphore_t done = dispatch_semaphore_create(0);
  __block vmnet_return_t status = 0;
  vmnet_return_t result = vmnet_stop_interface(handle->interface, handle->queue, ^(vmnet_return_t code) {
    status = code;
    dispatch_semaphore_signal(done);
  });
  if (result != VMNET_SUCCESS) {
    fprintf(stderr, "clankerd-network: vmnet_stop_interface status=%u\n", result);
    return CLANKERD_VMNET_STOP_ERROR;
  }
  if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, CLANKERD_VMNET_TIMEOUT_NS)) == 0) {
    dispatch_release(done);
    if (status != VMNET_SUCCESS) {
      fprintf(stderr, "clankerd-network: vmnet_stop_interface completion status=%u\n", status);
      dispatch_release(handle->queue);
      free(handle);
      return CLANKERD_VMNET_STOP_ERROR;
    }
    dispatch_release(handle->queue);
    free(handle);
    return CLANKERD_VMNET_STOP_OK;
  }
  // Reviewed by hand here; C against the macOS SDK is compiled on the Mac,
  // not on this Linux host. A hung vmnet call cannot be produced on demand,
  // so this timeout and the late completion cleanup remain unproved at
  // runtime. The Mac command gets no check.
  fprintf(stderr, "clankerd-network: vmnet_stop_interface timed out after 15 seconds\n");
  dispatch_async(dispatch_get_global_queue(DISPATCH_QUEUE_PRIORITY_DEFAULT, 0), ^{
    dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER);
    dispatch_release(done);
    vmnet_return_t final_status = status;
    if (final_status != VMNET_SUCCESS)
      fprintf(stderr, "clankerd-network: vmnet_stop_interface late completion status=%u\n", final_status);
    dispatch_release(handle->queue);
    free(handle);
    if (callback)
      callback(callback_context, final_status == VMNET_SUCCESS ? 1 : 0);
  });
  return CLANKERD_VMNET_STOP_TIMEOUT;
}
const uint64_t CLANKERD_VMNET_SHARED_MODE = VMNET_SHARED_MODE;
const uint64_t CLANKERD_VMNET_HOST_MODE = VMNET_HOST_MODE;
const uint64_t CLANKERD_VMNET_BRIDGED_MODE = VMNET_BRIDGED_MODE;

clankerd_interface* clankerd_vmnet_create(const char* identity, uint64_t operation, const char* start, const char* end,
                                          const char* mask, const char* prefix, const char* shared,
                                          char** actual_prefix, int* timed_out) {
  if (timed_out) *timed_out = 0;
  uuid_t id;
  if (uuid_parse(identity, id)) return NULL;
  clankerd_interface* handle = calloc(1, sizeof(*handle));
  if (!handle) return NULL;
  handle->queue = dispatch_queue_create("io.clankerd.vmnet", NULL);
  dispatch_semaphore_t done = dispatch_semaphore_create(0);
  xpc_object_t desc = xpc_dictionary_create(NULL, NULL, 0);
  xpc_dictionary_set_uuid(desc, vmnet_interface_id_key, id);
  xpc_dictionary_set_uint64(desc, vmnet_operation_mode_key, operation);
  set_string(desc, vmnet_start_address_key, start);
  set_string(desc, vmnet_end_address_key, end);
  set_string(desc, vmnet_subnet_mask_key, mask);
  set_string(desc, vmnet_nat66_prefix_key, prefix);
  set_string(desc, vmnet_shared_interface_name_key, shared);
  __block vmnet_return_t status = 0;
  __block xpc_object_t metadata = NULL;
  handle->interface = vmnet_start_interface(desc, handle->queue, ^(vmnet_return_t code, xpc_object_t info) {
    status = code;
    if (info) metadata = xpc_retain(info);
    dispatch_semaphore_signal(done);
  });
  xpc_release(desc);
  if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, CLANKERD_VMNET_TIMEOUT_NS)) != 0) {
    if (timed_out) *timed_out = 1;
    // Reviewed by hand here; C against the macOS SDK is compiled on the Mac,
    // not on this Linux host. A hung vmnet call cannot be produced on demand,
    // so this timeout and the late completion cleanup remain unproved at
    // runtime. The Mac command gets no check.
    fprintf(stderr, "clankerd-network: vmnet_start_interface timed out after 15 seconds\n");
    dispatch_async(dispatch_get_global_queue(DISPATCH_QUEUE_PRIORITY_DEFAULT, 0), ^{
      dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER);
      dispatch_release(done);
      if (metadata) {
        xpc_release(metadata);
        metadata = NULL;
      }
      if (handle->interface) {
        int stopped = clankerd_vmnet_stop(handle, NULL, NULL);
        if (stopped == CLANKERD_VMNET_STOP_ERROR)
          fprintf(stderr, "clankerd-network: cannot remove late vmnet interface\n");
      } else {
        dispatch_release(handle->queue);
        free(handle);
      }
    });
    return NULL;
  }
  dispatch_release(done);
  if (!handle->interface || status != VMNET_SUCCESS || !metadata) {
    if (metadata) xpc_release(metadata);
    if (handle->interface) {
      int stopped = clankerd_vmnet_stop(handle, NULL, NULL);
      if (stopped == CLANKERD_VMNET_STOP_ERROR)
        fprintf(stderr, "clankerd-network: cannot remove failed vmnet interface\n");
    } else {
      dispatch_release(handle->queue);
      free(handle);
    }
    return NULL;
  }
  uint64_t mtu = xpc_dictionary_get_uint64(metadata, vmnet_mtu_key);
  handle->max_packet = xpc_dictionary_get_uint64(metadata, vmnet_max_packet_size_key);
  const char* assigned = xpc_dictionary_get_string(metadata, vmnet_nat66_prefix_key);
  *actual_prefix = assigned ? strdup(assigned) : NULL;
  xpc_release(metadata);
  if (mtu < 576 || mtu > 65535 || handle->max_packet < mtu + 14 || handle->max_packet > 65536) {
    free(*actual_prefix);
    *actual_prefix = NULL;
    int stopped = clankerd_vmnet_stop(handle, NULL, NULL);
    if (stopped == CLANKERD_VMNET_STOP_ERROR)
      fprintf(stderr, "clankerd-network: cannot remove invalid vmnet interface\n");
    return NULL;
  }
  return handle;
}
int clankerd_vmnet_watch(clankerd_interface* handle, int fd) {
  return vmnet_interface_set_event_callback(handle->interface, VMNET_INTERFACE_PACKETS_AVAILABLE, handle->queue,
                                            ^(interface_event_t event, xpc_object_t metadata) {
                                              unsigned char signal = 0;
                                              if (send(fd, &signal, 1, 0) < 0 && errno != EAGAIN && errno != ENOBUFS)
                                                fprintf(stderr, "clankerd-network: cannot wake packet worker errno=%d\n", errno);
                                            }) == VMNET_SUCCESS
             ? 0
             : -1;
}
int clankerd_vmnet_read(clankerd_interface* handle, unsigned char* buffers, size_t stride, size_t* sizes,
                        int capacity) {
  struct iovec iov[capacity];
  struct vmpktdesc packets[capacity];
  for (int i = 0; i < capacity; i++) {
    iov[i] = (struct iovec){buffers + i * stride, handle->max_packet};
    packets[i] = (struct vmpktdesc){handle->max_packet, &iov[i], 1, 0};
  }
  int count = capacity;
  vmnet_return_t status = vmnet_read(handle->interface, packets, &count);
  if (status != VMNET_SUCCESS) {
    fprintf(stderr, "clankerd-network: vmnet_read status=%u count=%d\n", status, count);
    return -1;
  }
  for (int i = 0; i < count; i++) sizes[i] = packets[i].vm_pkt_size;
  return count;
}
int clankerd_vmnet_write(clankerd_interface* handle, unsigned char* buffer, size_t size) {
  if (size < 14 || size > handle->max_packet) {
    fprintf(stderr, "clankerd-network: vmnet_write invalid size=%zu max=%zu\n", size, handle->max_packet);
    return -1;
  }
  struct iovec iov = {buffer, size};
  struct vmpktdesc packet = {size, &iov, 1, 0};
  int count = 1;
  vmnet_return_t status = vmnet_write(handle->interface, &packet, &count);
  if (status == VMNET_BUFFER_EXHAUSTED || (status == VMNET_SUCCESS && count == 0)) return 1;
  if (status != VMNET_SUCCESS || count != 1) {
    fprintf(stderr, "clankerd-network: vmnet_write status=%u count=%d size=%zu max=%zu\n", status, count, size,
            handle->max_packet);
    return -1;
  }
  return 0;
}
char* clankerd_vmnet_list(void) {
  xpc_object_t list = vmnet_copy_shared_interface_list();
  if (!list) return NULL;
  size_t length = 1;
  for (size_t i = 0; i < xpc_array_get_count(list); i++) {
    const char* name = xpc_array_get_string(list, i);
    if (name) length += strlen(name) + 1;
  }
  char* output = calloc(length, 1);
  if (output)
    for (size_t i = 0; i < xpc_array_get_count(list); i++) {
      const char* name = xpc_array_get_string(list, i);
      if (name) {
        strcat(output, name);
        strcat(output, "\n");
      }
    }
  xpc_release(list);
  return output;
}
