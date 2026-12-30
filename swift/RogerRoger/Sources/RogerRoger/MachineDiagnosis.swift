import ClankerdFFI

enum MachineDiagnosis {
    /// What the user can do about a machine that ended without being stopped; `nil` when nothing is wrong.
    static func nextAction(for record: MachineRecord) -> String? {
        let start = MenuCommands.Machine.start.label
        let state = record.summary.state
        if state.status == "running" {
            return record.workload.isExited ? "\(MenuCommands.Machine.stop.label), then \(start)." : nil
        }
        if !state.error.isEmpty { return "Fix the cause, then \(start)." }
        return state.status == "dead" ? "\(start) to run it again." : nil
    }
}
