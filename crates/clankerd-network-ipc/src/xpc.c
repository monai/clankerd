#include <CoreFoundation/CoreFoundation.h>
#include <Security/SecBase.h>
#include <Security/SecCode.h>
#include <dispatch/dispatch.h>
#include <signal.h>
#include <stdlib.h>
#include <sys/types.h>
#include <unistd.h>
#include <xpc/xpc.h>

#ifndef CLANKERD_NETWORK_SERVICE
#define CLANKERD_NETWORK_SERVICE "io.clankerd.network"
#endif
#define SERVICE CLANKERD_NETWORK_SERVICE
typedef bool (*handler_t)(xpc_object_t, xpc_object_t, unsigned long long, void*);
typedef void (*disconnect_t)(unsigned long long, void*);
typedef bool (*peer_t)(int64_t, const char*, const char*, void*);

static char* utf8_from_cfstring(CFStringRef value) {
  if (!value) return NULL;
  CFIndex size = CFStringGetMaximumSizeForEncoding(CFStringGetLength(value),
                                                   kCFStringEncodingUTF8);
  char* buffer = malloc((size_t)size);
  if (!buffer) return NULL;
  if (!CFStringGetCString(value, buffer, size, kCFStringEncodingUTF8)) {
    free(buffer);
    return NULL;
  }
  return buffer;
}

// Fill *identifier_out / *team_out with malloc'd UTF-8, or NULL when the
// process has no signature (identifier) or no Team ID (ad hoc, team).
static void signing_info(pid_t pid, char** identifier_out, char** team_out) {
  *identifier_out = NULL;
  *team_out = NULL;
  CFNumberRef pid_number = CFNumberCreate(kCFAllocatorDefault, kCFNumberSInt32Type, &pid);
  if (!pid_number) return;
  const void* keys[] = {(const void*)kSecGuestAttributePid};
  const void* values[] = {(const void*)pid_number};
  CFDictionaryRef attributes = CFDictionaryCreate(
      kCFAllocatorDefault, keys, values, 1, &kCFTypeDictionaryKeyCallBacks,
      &kCFTypeDictionaryValueCallBacks);
  CFRelease(pid_number);
  if (!attributes) return;
  SecCodeRef code = NULL;
  OSStatus status =
      SecCodeCopyGuestWithAttributes(NULL, attributes, kSecCSDefaultFlags, &code);
  CFRelease(attributes);
  if (status != errSecSuccess || !code) return;
  CFDictionaryRef info = NULL;
  if (SecCodeCopySigningInformation((SecStaticCodeRef)code, kSecCSSigningInformation, &info) ==
          errSecSuccess &&
      info) {
    *identifier_out = utf8_from_cfstring(
        (CFStringRef)CFDictionaryGetValue(info, kSecCodeInfoIdentifier));
    *team_out = utf8_from_cfstring(
        (CFStringRef)CFDictionaryGetValue(info, kSecCodeInfoTeamIdentifier));
    CFRelease(info);
  }
  CFRelease(code);
}

char* clankerd_own_team_id(void) {
  char* identifier = NULL;
  char* team = NULL;
  signing_info(getpid(), &identifier, &team);
  free(identifier);
  return team;
}

void* clankerd_xpc_connect(void) {
  xpc_connection_t connection =
      xpc_connection_create_mach_service(SERVICE, NULL, XPC_CONNECTION_MACH_SERVICE_PRIVILEGED);
  if (!connection) return NULL;
  xpc_connection_set_event_handler(connection, ^(xpc_object_t event) {
    (void)event;
  });
  xpc_connection_resume(connection);
  return connection;
}
void clankerd_xpc_serve(void* context, handler_t handler, disconnect_t disconnected,
                        peer_t peer) {
  signal(SIGTERM, SIG_IGN);
  dispatch_source_t termination = dispatch_source_create(DISPATCH_SOURCE_TYPE_SIGNAL, SIGTERM, 0,
                                                         dispatch_get_global_queue(DISPATCH_QUEUE_PRIORITY_DEFAULT, 0));
  dispatch_source_set_event_handler(termination, ^{
    exit(0);
  });
  dispatch_resume(termination);
  xpc_connection_t listener =
      xpc_connection_create_mach_service(SERVICE, dispatch_get_main_queue(), XPC_CONNECTION_MACH_SERVICE_LISTENER);
  if (!listener) exit(1);
  __block unsigned long long next = 0;
  xpc_connection_set_event_handler(listener, ^(xpc_object_t event) {
    if (xpc_get_type(event) != XPC_TYPE_CONNECTION) return;
    xpc_connection_t connection = (xpc_connection_t)event;
    int64_t pid = xpc_connection_get_pid(connection);
    char* identifier = NULL;
    char* team = NULL;
    signing_info((pid_t)pid, &identifier, &team);
    bool accepted = peer(pid, identifier, team, context);
    free(identifier);
    free(team);
    if (!accepted) {
      xpc_connection_cancel(connection);
      return;
    }
    unsigned long long identity = ++next;
    xpc_connection_set_event_handler(connection, ^(xpc_object_t request) {
      if (xpc_get_type(request) == XPC_TYPE_ERROR) {
        disconnected(identity, context);
        return;
      }
      if (xpc_get_type(request) != XPC_TYPE_DICTIONARY) return;
      xpc_object_t reply = xpc_dictionary_create_reply(request);
      if (!reply) return;
      if (handler(request, reply, identity, context)) {
        xpc_connection_send_message(connection, reply);
      } else {
        xpc_connection_cancel(connection);
      }
      xpc_release(reply);
    });
    xpc_connection_resume(connection);
  });
  xpc_connection_resume(listener);
  dispatch_main();
}

xpc_object_t clankerd_xpc_dictionary_keys(xpc_object_t dictionary) {
  xpc_object_t keys = xpc_array_create(NULL, 0);
  xpc_dictionary_apply(dictionary, ^bool(const char* key, xpc_object_t value) {
    (void)value;
    xpc_object_t string = xpc_string_create(key);
    xpc_array_append_value(keys, string);
    xpc_release(string);
    return true;
  });
  return keys;
}
