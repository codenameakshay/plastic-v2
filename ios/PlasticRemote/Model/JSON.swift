import Foundation

/// The Mac's data as it sent it. The phone keeps fields it does not know, so a newer Mac loses nothing.
nonisolated enum JSON: Hashable, Sendable {
    case null, bool(Bool), int(Int64), number(Double), string(String), array([JSON]), object([String: JSON])

    init(_ data: Data) throws {
        self.init(any: try JSONSerialization.jsonObject(with: data, options: .fragmentsAllowed))
    }

    init(any value: Any) {
        switch value {
        case let text as String: self = .string(text)
        case let number as NSNumber:
            if CFGetTypeID(number) == CFBooleanGetTypeID() { self = .bool(number.boolValue) }
            else if CFNumberIsFloatType(number) { self = .number(number.doubleValue) }
            else { self = .int(number.int64Value) }
        case let list as [Any]: self = .array(list.map(JSON.init(any:)))
        case let map as [String: Any]: self = .object(map.mapValues(JSON.init(any:)))
        default: self = .null
        }
    }

    var any: Any {
        switch self {
        case .null: NSNull()
        case .bool(let value): value
        case .int(let value): NSNumber(value: value)
        case .number(let value): value.isFinite ? NSNumber(value: value) : NSNull()
        case .string(let value): value
        case .array(let value): value.map(\.any)
        case .object(let value): value.mapValues(\.any)
        }
    }

    var data: Data { (try? JSONSerialization.data(withJSONObject: any, options: [.fragmentsAllowed, .sortedKeys])) ?? Data("null".utf8) }

    subscript(key: String) -> JSON {
        get { if case .object(let map) = self { map[key] ?? .null } else { .null } }
        set {
            var map = object ?? [:]
            map[key] = newValue
            self = .object(map)
        }
    }

    subscript(index: Int) -> JSON {
        if case .array(let list) = self, list.indices.contains(index) { list[index] } else { .null }
    }

    /// Reads a path such as `["look", "transform", "x"]`.
    subscript(path path: [String]) -> JSON { path.reduce(self) { $0[$1] } }

    var isNull: Bool { self == .null }
    var string: String? { if case .string(let value) = self { value } else { nil } }
    var bool: Bool? { if case .bool(let value) = self { value } else { nil } }
    var int: Int64? {
        switch self {
        case .int(let value): value
        case .number(let value): Int64(exactly: value.rounded())
        default: nil
        }
    }
    var double: Double? {
        switch self {
        case .int(let value): Double(value)
        case .number(let value): value
        default: nil
        }
    }
    var array: [JSON]? { if case .array(let value) = self { value } else { nil } }
    var object: [String: JSON]? { if case .object(let value) = self { value } else { nil } }

    /// The Mac's patch rule: objects merge, everything else is replaced.
    func merging(_ change: JSON) -> JSON {
        guard case .object(let new) = change, case .object(var old) = self else { return change }
        for (key, value) in new { old[key] = old[key]?.merging(value) ?? value }
        return .object(old)
    }

    /// `{"a": {"b": value}}` from a path.
    static func nested(_ path: [String], _ value: JSON) -> JSON {
        path.reversed().reduce(value) { .object([$1: $0]) }
    }
}

extension JSON: ExpressibleByStringLiteral, ExpressibleByBooleanLiteral, ExpressibleByIntegerLiteral, ExpressibleByFloatLiteral,
    ExpressibleByArrayLiteral, ExpressibleByDictionaryLiteral, ExpressibleByNilLiteral {
    nonisolated init(stringLiteral value: String) { self = .string(value) }
    nonisolated init(booleanLiteral value: Bool) { self = .bool(value) }
    nonisolated init(integerLiteral value: Int64) { self = .int(value) }
    nonisolated init(floatLiteral value: Double) { self = .number(value) }
    nonisolated init(arrayLiteral elements: JSON...) { self = .array(elements) }
    nonisolated init(dictionaryLiteral elements: (String, JSON)...) { self = .object(Dictionary(elements) { $1 }) }
    nonisolated init(nilLiteral: ()) { self = .null }
}
