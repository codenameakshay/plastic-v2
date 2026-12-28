import Foundation

/// The parts of the Adjust panel that only calculate.
nonisolated enum InspectorMath {
    /// Fills an open edit from the Mac. `{"$": [c, k, …]}` stands for `c + k·v + …`, and `{"#": …}` for the same as a whole number.
    static func fill(_ node: JSON, _ values: [Double]) -> JSON {
        func line(_ terms: [JSON]) -> Double {
            zip(terms.dropFirst(), values).reduce(terms.first?.double ?? 0) { $0 + ($1.0.double ?? 0) * $1.1 }
        }
        switch node {
        case .array(let items): return .array(items.map { fill($0, values) })
        case .object(let map):
            if let terms = map["$"]?.array { return .number(line(terms)) }
            if let terms = map["#"]?.array { return Int64(exactly: line(terms).rounded()).map(JSON.int) ?? .null }
            return .object(map.mapValues { fill($0, values) })
        default: return node
        }
    }

    /// Puts curve points into the place that the Mac left open for them.
    static func fill(_ node: JSON, points: [[Double]]) -> JSON {
        switch node {
        case .string("$points"): list(points)
        case .array(let items): .array(items.map { fill($0, points: points) })
        case .object(let map): .object(map.mapValues { fill($0, points: points) })
        default: node
        }
    }

    static func list(_ points: [[Double]]) -> JSON { .array(points.map { .array($0.map(JSON.number)) }) }

    /// Reads "22 px", "1,5" or "-3". Nil when it is not a number.
    static func number(_ text: String, unit: String) -> Double? {
        var text = text.trimmingCharacters(in: .whitespaces)
        if !unit.isEmpty, text.lowercased().hasSuffix(unit.lowercased()) { text = String(text.dropLast(unit.count)) }
        text = text.trimmingCharacters(in: .whitespaces)
        if !text.contains(".") { text = text.replacingOccurrences(of: ",", with: ".") }
        return Double(text).flatMap { $0.isFinite ? $0 : nil }
    }

    /// The nearest value that the Mac keeps apart from its neighbours.
    static func snap(_ value: Double, min: Double, max: Double, grid: Double) -> Double {
        // The shadow of a title has no real limits, only the largest number there is. Counted from that, the value itself gets lost.
        let origin = abs(min) < 1e9 ? min : 0
        let snapped = grid > 0 ? origin + ((value - origin) / grid).rounded() * grid : value
        return Swift.min(Swift.max(snapped, min), max)
    }

    static func fraction(of value: Double, min: Double, max: Double, log scale: Bool) -> Double {
        guard max > min else { return 0 }
        let value = Swift.min(Swift.max(value, min), max)
        return scale && min > 0 ? log(value / min) / log(max / min) : (value - min) / (max - min)
    }

    static func value(at fraction: Double, min: Double, max: Double, grid: Double, log scale: Bool) -> Double {
        let fraction = Swift.min(Swift.max(fraction, 0), 1)
        let raw = scale && min > 0 ? min * pow(max / min, fraction) : min + fraction * (max - min)
        return snap(raw, min: min, max: max, grid: grid)
    }

    /// How many decimals a value needs, so that one step can be seen.
    static func decimals(step: Double) -> Int {
        guard step > 0, step.isFinite else { return 2 }
        // Steps such as 0.001 are stored a little below or above the round number.
        return Int(Swift.min(Swift.max((-log10(step) - 1e-9).rounded(.up), 0), 6))
    }

    /// The opacity of `#RRGGBBAA`, from 0 to 255. A colour without one is opaque.
    static func alpha(ofHex hex: String) -> Int64 {
        hex.count == 9 ? Int64(hex.suffix(2), radix: 16) ?? 255 : 255
    }

    /// Red, green, blue and opacity of `#RRGGBB` or `#RRGGBBAA`, from 0 to 1.
    static func channels(ofHex hex: String) -> [Double] {
        let value = UInt32(hex.dropFirst().prefix(6), radix: 16) ?? 0
        return [16, 8, 0].map { Double(value >> $0 & 255) / 255 } + [Double(alpha(ofHex: hex)) / 255]
    }

    /// Moves a curve point, held between its neighbours, or adds one. Nil when a new point would sit on another.
    static func curve(_ points: [[Double]], moving index: Int?, to x: Double, _ y: Double, gap: Double) -> (points: [[Double]], index: Int)? {
        var points = points
        guard let index else {
            guard points.allSatisfy({ abs($0[0] - x) >= gap }) else { return nil }
            let place = points.firstIndex { $0[0] > x } ?? points.count
            points.insert([x, y], at: place)
            return (points, place)
        }
        guard points.indices.contains(index) else { return nil }
        // Points from elsewhere can be closer than that. They stay where they are.
        let old = points[index][0]
        let low = index > 0 ? Swift.min(points[index - 1][0] + gap, old) : 0
        let high = index + 1 < points.count ? Swift.max(points[index + 1][0] - gap, old) : 1
        points[index] = [Swift.min(Swift.max(x, low), high), y]
        return (points, index)
    }

    /// Cuts a text into pieces of at most `size` bytes, never inside a character.
    static func pieces(of data: Data, size: Int) -> [String] {
        var pieces: [String] = []
        var start = data.startIndex
        while start < data.endIndex {
            var end = Swift.min(start + size, data.endIndex)
            while end < data.endIndex, end > start + 1, data[end] & 0xC0 == 0x80 { end -= 1 }
            pieces.append(String(decoding: data[start..<end], as: UTF8.self))
            start = end
        }
        return pieces
    }
}
