import ClankerdFFI

enum MachineDiagnosis {
    static func section(for record: MachineRecord) -> InspectorSection? {
        let start = MenuCommands.Machine.start.label
        let state = record.summary.state
        let rows: [InspectorRow]
        if state.status == "running" {
            guard record.workload.isExited else { return nil }
            rows = [
                InspectorRow(id: "what-happened", label: "What happened", value: "The workload ended, but the machine is still running. \(MenuCommands.Machine.runCommand.label) and \(MenuCommands.Machine.shell.label) need a running workload."),
                InspectorRow(id: "next-action", label: "Next action", value: "\(MenuCommands.Machine.stop.label), then \(start)."),
            ]
        } else if !state.error.isEmpty {
            rows = [
                InspectorRow(id: "what-happened", label: "What happened", value: "The last start failed."),
                InspectorRow(id: "next-action", label: "Next action", value: "Fix the cause, then \(start)."),
            ]
        } else if state.status == "dead" {
            rows = [
                InspectorRow(id: "what-happened", label: "What happened", value: "The machine ended without being asked to, as after a crash or a host restart."),
                InspectorRow(id: "next-action", label: "Next action", value: "\(start) to run it again."),
            ]
        } else {
            return nil
        }
        return InspectorSection(id: "next", title: "Next step", rows: rows)
    }
}
