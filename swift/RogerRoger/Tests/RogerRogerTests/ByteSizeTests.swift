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

    @Test(arguments: [
        ("", "Enter a size."),
        ("-1G", "A size can't be negative."),
        ("abc", "\"abc\" isn't a size. Use a number with k, m, g or t, such as 8G."),
        ("1x", "\"1x\" isn't a size. Use a number with k, m, g or t, such as 8G."),
        ("1GG", "\"1GG\" isn't a size. Use a number with k, m, g or t, such as 8G."),
        ("\u{661}G", "\"\u{661}G\" isn't a size. Use a number with k, m, g or t, such as 8G."),
        ("1.5", "\"1.5\" isn't a whole number of bytes."),
        ("99999999999t", "\"99999999999t\" is too large."),
    ])
    func rejects(input: String, reason: String) {
        let failure = #expect(throws: ByteSize.Failure.self, "input \"\(input)\": expected an error") {
            try ByteSize.parse(input)
        }
        #expect(failure?.description == reason, "input \"\(input)\": expected \"\(reason)\", got \"\(failure?.description ?? "no error")\"")
    }
}
