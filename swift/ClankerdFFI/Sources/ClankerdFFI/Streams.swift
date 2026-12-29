import Foundation

// AsyncThrowingStream wrappers over the pull-based `async next()`
// objects: nothing is read before the consumer asks. `cancel()` is
// called when the consuming task is cancelled, which ends a pending
// `next()`, and when the AsyncThrowingStream is released.

private final class CancelOnRelease: Sendable {
    let cancel: @Sendable () -> Void

    init(_ cancel: @escaping @Sendable () -> Void) {
        self.cancel = cancel
    }

    deinit {
        cancel()
    }
}

private func makeStream<Element>(
    next: @escaping @Sendable () async throws -> Element?,
    cancel: @escaping @Sendable () -> Void
) -> AsyncThrowingStream<Element, any Error> {
    // `AsyncThrowingStream(unfolding:)` has no `onTermination`.
    let release = CancelOnRelease(cancel)
    return AsyncThrowingStream(unfolding: {
        try await withTaskCancellationHandler {
            try await next()
        } onCancel: {
            release.cancel()
        }
    })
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
        return makeStream(next: { try await stream.next().map { Array($0) } }, cancel: { stream.cancel() })
    }
}

extension EngineEventsStream {
    public func stream() -> AsyncThrowingStream<EngineEvent, any Error> {
        let events = self
        return makeStream(next: { try await events.next() }, cancel: { events.cancel() })
    }
}
