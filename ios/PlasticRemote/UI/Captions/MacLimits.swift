import SwiftUI

/// A number the Mac lets the phone set: its name, unit, range, first value and step.
nonisolated struct MacLimit: Equatable, Sendable {
    let label: String
    let unit: String
    let range: ClosedRange<Double>
    let initial: Double
    let step: Double

    init?(_ json: JSON) {
        guard let low = json["min"].double, let high = json["max"].double, low < high,
              let step = json["step"].double, step > 0 else { return nil }
        label = json["label"].string ?? ""
        unit = json["unit"].string ?? ""
        range = low...high
        initial = min(max(json["default"].double ?? low, low), high)
        self.step = step
    }

    func text(_ value: Double) -> String {
        if unit == "%" { return "\(Int((value * 100).rounded()))%" }
        let digits = step >= 1 ? 0 : step >= 0.1 ? 1 : 2
        let number = String(format: "%.\(digits)f", value)
        return unit.isEmpty ? number : "\(number) \(unit)"
    }
}

/// The Mac's limits by name, and what the user chose. Without a choice the Mac uses its own default.
nonisolated struct MacLimits: Equatable, Sendable {
    private(set) var all: [String: MacLimit] = [:]
    var chosen: [String: Double] = [:]

    mutating func read(_ json: JSON) { all = (json.object ?? [:]).compactMapValues(MacLimit.init) }
    func value(_ name: String) -> Double { chosen[name] ?? all[name]?.initial ?? 0 }
    func json(_ name: String) -> JSON { chosen[name].map(JSON.number) ?? .null }
}

struct LimitSlider: View {
    @Binding var limits: MacLimits
    let name: String

    var body: some View {
        if let limit = limits.all[name] {
            let text = limit.text(limits.value(name))
            VStack(alignment: .leading, spacing: 2) {
                HStack {
                    Text(limit.label).font(.caption).foregroundStyle(Theme.secondary)
                    Spacer()
                    Text(text).font(.caption.monospacedDigit())
                }
                .accessibilityHidden(true)
                Slider(value: Binding(get: { limits.value(name) }, set: { limits.chosen[name] = $0 }), in: limit.range, step: limit.step)
                    .frame(minHeight: 44)
                    .accessibilityLabel(limit.label)
                    .accessibilityValue(text)
                    .accessibilityIdentifier("limit.\(name)")
            }
        }
    }
}

/// Languages the Mac can listen for, named in the phone's language.
struct LanguagePicker: View {
    let codes: [String]
    @Binding var language: String

    static func name(_ code: String) -> String { Locale.current.localizedString(forLanguageCode: code) ?? code }

    var body: some View {
        Picker("Language", selection: $language) {
            Text("Auto-detect").tag("auto")
            ForEach(codes.sorted { Self.name($0).localizedStandardCompare(Self.name($1)) == .orderedAscending }, id: \.self) { code in
                Text(Self.name(code)).tag(code)
            }
        }
        .pickerStyle(.navigationLink)
        .accessibilityIdentifier("transcript.language")
    }
}
