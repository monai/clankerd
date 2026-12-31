import AppKit
import ApplicationServices

enum Input {
    private static let codes: [String: CGKeyCode] = {
        var table: [String: CGKeyCode] = [
            "a": 0, "s": 1, "d": 2, "f": 3, "h": 4, "g": 5, "z": 6, "x": 7, "c": 8, "v": 9, "b": 11, "q": 12, "w": 13, "e": 14, "r": 15,
            "y": 16, "t": 17, "1": 18, "2": 19, "3": 20, "4": 21, "6": 22, "5": 23, "=": 24, "9": 25, "7": 26, "-": 27, "8": 28, "0": 29,
            "]": 30, "o": 31, "u": 32, "[": 33, "i": 34, "p": 35, "return": 36, "l": 37, "j": 38, "'": 39, "k": 40, ";": 41, "\\": 42,
            ",": 43, "/": 44, "n": 45, "m": 46, ".": 47, "tab": 48, "space": 49, "`": 50, "delete": 51, "escape": 53,
            "forwarddelete": 117, "left": 123, "right": 124, "down": 125, "up": 126,
        ]
        for (index, code) in [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111].enumerated() { table["f\(index + 1)"] = CGKeyCode(code) }
        return table
    }()

    private static let modifiers: [String: CGEventFlags] = [
        "cmd": .maskCommand, "shift": .maskShift, "alt": .maskAlternate, "option": .maskAlternate, "ctrl": .maskControl,
    ]

    /// A chord such as `cmd+shift+r` or `ctrl+cmd+t`, posted to whichever app is frontmost.
    static func key(_ chord: String) throws {
        var flags = CGEventFlags()
        var code: CGKeyCode?
        for part in chord.lowercased().split(separator: "+", omittingEmptySubsequences: false).map(String.init) {
            if let flag = modifiers[part] { flags.insert(flag) } else if let known = codes[part] { code = known } else { throw Fail("unknown key \"\(part)\" in \"\(chord)\"") }
        }
        guard let code else { throw Fail("no key in \"\(chord)\"") }
        for down in [true, false] {
            let event = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)!
            event.flags = flags
            event.post(tap: .cghidEventTap)
        }
        usleep(30_000)
    }

    private static let shifted: [Character: Character] = {
        var table: [Character: Character] = [:]
        for (plain, shift) in zip("1234567890-=[]\\;',./`", "!@#$%^&*()_+{}|:\"<>?~") { table[shift] = plain }
        return table
    }()

    /// Keys, not Unicode strings: the guest drops key events that carry only a Unicode string.
    static func type(_ text: String, delay: UInt32 = 12_000) {
        for character in text {
            var plain = character
            var flags = CGEventFlags()
            if let base = shifted[character] {
                plain = base
                flags = .maskShift
            } else if character.isUppercase, character.isASCII {
                plain = Character(character.lowercased())
                flags = .maskShift
            }
            for down in [true, false] {
                if let code = codes[String(plain)] {
                    let event = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)!
                    event.flags = flags
                    event.post(tap: .cghidEventTap)
                } else {
                    let units = Array(String(character).utf16)
                    let event = CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: down)!
                    event.keyboardSetUnicodeString(stringLength: units.count, unicodeString: units)
                    event.post(tap: .cghidEventTap)
                }
            }
            usleep(delay)
        }
    }

    static func click(at point: CGPoint, count: Int64 = 1, right: Bool = false, command: Bool = false) {
        let (down, up, button): (CGEventType, CGEventType, CGMouseButton) = right ? (.rightMouseDown, .rightMouseUp, .right) : (.leftMouseDown, .leftMouseUp, .left)
        CGEvent(mouseEventSource: nil, mouseType: .mouseMoved, mouseCursorPosition: point, mouseButton: .left)!.post(tap: .cghidEventTap)
        usleep(50_000)
        for index in 1...count {
            for type in [down, up] {
                let event = CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: point, mouseButton: button)!
                event.setIntegerValueField(.mouseEventClickState, value: Int64(index))
                if command { event.flags = .maskCommand }
                event.post(tap: .cghidEventTap)
                usleep(20_000)
            }
        }
    }

    /// Press, move in small steps, release: a short `left_click_drag` does not start a Finder drag.
    static func drag(from start: CGPoint, to end: CGPoint) {
        func post(_ type: CGEventType, _ point: CGPoint) {
            CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: point, mouseButton: .left)!.post(tap: .cghidEventTap)
            usleep(20_000)
        }
        post(.mouseMoved, start)
        post(.leftMouseDown, start)
        let steps = 25
        for step in 1...steps {
            let fraction = CGFloat(step) / CGFloat(steps)
            post(.leftMouseDragged, CGPoint(x: start.x + (end.x - start.x) * fraction, y: start.y + (end.y - start.y) * fraction))
        }
        usleep(200_000)
        post(.leftMouseUp, end)
    }

    static func center(_ element: Element) throws -> CGPoint {
        guard let frame = element.frame else { throw Fail("\(element.describe) has no position") }
        return CGPoint(x: frame.midX, y: frame.midY)
    }
}
