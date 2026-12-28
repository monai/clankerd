import Foundation

// AsyncThrowingStream wrappers over the pull-based `async next()`
// objects. Cancelling the consuming task cancels the inner task and
// calls `cancel()` on the stream, so a dropped task stops the guest
// process instead of waiting for the next chunk.

private func makeStream<Element>(
    next: @escaping () async throws -> Element?,
    cancel: @escaping () -> Void
) -> AsyncThrowingStream<Element, any Error> {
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
            } catch {
                continuation.finish(throwing: error)
            }
        }
        continuation.onTermination = { _ in
            task.cancel()
            cancel()
        }
    }
}

extension MachineExecStream {
    public func chunks() -> AsyncThrowingStream<OutputChunk, any Error> {
        let stream = self
        return makeStream(next: { try await stream.next() }, cancel: { stream.cancel() })
    }
}

extension MachineRunStream {
    public func chunks() -> AsyncThrowingStream<OutputChunk, any Error> {
        let stream = self
        return makeStream(next: { try await stream.next() }, cancel: { stream.cancel() })
    }
}

extension MachineLogsStream {
    public func chunks() -> AsyncThrowingStream<[UInt8], any Error> {
        let stream = self
        return makeStream(next: { try await stream.next().map { Array($0) } }, cancel: {})
    }
}

extension EngineEventsStream {
    public func stream() -> AsyncThrowingStream<EngineEvent, any Error> {
        let events = self
        return makeStream(next: { try await events.next() }, cancel: {})
    }
}
