import Foundation

// AsyncThrowingStream wrappers over the pull-based `async next()`
// objects. Cancelling the consuming task cancels the inner task and
// calls `cancel()` on the stream, so a dropped task stops the guest
// process instead of waiting for the next chunk.

private func makeStream<Element>(
    next: @escaping () async throws -> Element?,
    cancel: @escaping () -> Void
) -> AsyncThrowingStream<Element, ClankerdError> {
    AsyncThrowingStream(bufferingPolicy: .unbounded) { continuation in
        let task = Task {
            do {
                while !Task.isCancelled {
                    guard let element = try await next() else {
                        continuation.finish()
                        return
                    }
                    if Task.isCancelled { break }
                    continuation.yield(element)
                }
                continuation.finish()
            } catch let error as ClankerdError {
                continuation.finish(throwing: error)
            } catch {
                continuation.finish(throwing: ClankerdError.system(message: "\(error)"))
            }
        }
        continuation.onTermination = { _ in
            task.cancel()
            cancel()
        }
    }
}

extension MachineExecStream {
    func chunks() -> AsyncThrowingStream<OutputChunk, ClankerdError> {
        let stream = self
        return makeStream(next: { try await stream.next() }, cancel: { stream.cancel() })
    }
}

extension MachineRunStream {
    func chunks() -> AsyncThrowingStream<OutputChunk, ClankerdError> {
        let stream = self
        return makeStream(next: { try await stream.next() }, cancel: { stream.cancel() })
    }
}

extension MachineLogsStream {
    func chunks() -> AsyncThrowingStream<[UInt8], ClankerdError> {
        let stream = self
        return makeStream(next: { try await stream.next() }, cancel: {})
    }
}

extension EngineEventsStream {
    func stream() -> AsyncThrowingStream<EngineEvent, ClankerdError> {
        let events = self
        return makeStream(next: { try await events.next() }, cancel: {})
    }
}
