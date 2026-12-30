import Testing
@testable import RogerRoger

@Suite struct ByteSizeTests {
    @Test(arguments: [
        ("1024", 1024), ("1k", 1024), ("1K", 1024), ("1kB", 1024), ("1KiB", 1024),
        ("8G", 8_589_934_592), ("8g", 8_589_934_592), ("8GB", 8_589_934_592), ("8GiB", 8_589_934_592),
        ("1.5G", 1_610_612_736), ("16g", 17_179_869_184), ("1t", 1_099_511_627_776),
    ] as [(String, UInt64)])
    func accepts(input: String, expected: UInt64) throws {
        let actual = try ByteSize.parse(input)
        #expect(actual == expected, "input \"\(input)\": expected \(expected), got \(actual)")
    }

    @Test(arguments: ["", "abc", "-1G", "1.5", "1x", "1GG"])
    func rejects(input: String) {
        #expect(throws: ByteSize.Failure.self, "input \"\(input)\": expected an error") {
            try ByteSize.parse(input)
        }
    }
}
