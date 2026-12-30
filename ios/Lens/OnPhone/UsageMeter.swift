import Foundation

/// What the models cost: from Resources/ai-prices.json, which has the day they were looked up and the providers' own pages they
/// are from. Nothing is written here, and a model that is not in it is capped by the number of requests.
struct AIPrices: Codable, Sendable, Equatable {
    /// US dollars for a million tokens, and for one search.
    struct Price: Codable, Sendable, Equatable {
        var input: Double
        var cached: Double?
        var output: Double
        var search: Double?

        func cost(_ used: AIUsage) -> Double {
            (Double(max(used.input - used.cached, 0)) * input + Double(used.cached) * (cached ?? input) + Double(used.output) * output) / 1_000_000
                + Double(used.searches) * (search ?? 0)
        }
    }

    /// The day they were looked up.
    var date = ""
    var models: [String: Price] = [:]
    /// The page they are from, by `AISettings.Provider`.
    var sources: [String: String]? = nil

    /// The ones in the app.
    static let bundled: AIPrices = Bundle.main.url(forResource: "ai-prices", withExtension: "json")
        .flatMap { try? Data(contentsOf: $0) }.flatMap { try? JSONDecoder().decode(AIPrices.self, from: $0) } ?? AIPrices()

    /// A name with the day of its making at the end ("...-20261001", "...-2026-10-01") is the same model.
    func price(_ model: String) -> Price? {
        models[model] ?? models[model.replacingOccurrences(of: "-20\\d{2}-?\\d{2}-?\\d{2}$", with: "", options: .regularExpression)]
    }
}

/// What is asked of the wearer's own account, counted by day, with a limit that holds: once the day's is used
/// up nothing more is sent until midnight, and cards stop before that. The amounts are an estimate; the limit
/// set at the provider is the one that counts there.
final class UsageMeter: @unchecked Sendable {
    struct Cap: Codable, Sendable, Equatable {
        /// US dollars a day.
        var dollars = 1.0
        /// At this share of it cards stop, so that a question can still be answered.
        var cardsShare = 0.8
        /// For models with no known price.
        var requests = 500
        /// Switched off by the owner: everything is still counted, and nothing is stopped.
        var off: Bool? = nil
    }

    struct Day: Codable, Sendable, Equatable {
        /// "2026-12-29", by the phone's clock.
        var day: String
        /// Sent, whether or not anything came of it.
        var requests = 0
        /// Of those, to a model with no known price.
        var unpriced = 0
        var used = AIUsage()
        var dollars = 0.0
        /// The dollars, by purpose.
        var by: [String: Double] = [:]
        /// Answers for which the provider did not say how much they used.
        var guessed = 0
        /// Asked of the model on the phone itself, by purpose. They cost nothing and no limit counts them.
        var onPhone: [String: Int]? = nil
    }

    /// Set aside for a request that is on its way.
    struct Held: Sendable {
        fileprivate let id: UUID
        fileprivate let purpose: AIRequest.Purpose
        fileprivate let price: AIPrices.Price?
        fileprivate let most: Double
    }

    private static let kept = 30
    private let defaults: UserDefaults
    private let name: String
    private let now: @Sendable () -> Date
    let prices: AIPrices
    private let lock = NSLock()
    private var all: [Day]
    private var limit: Cap
    private var held: [UUID: Double] = [:]

    /// UserDefaults may be used from anywhere; this one is only touched with the lock held.
    init(prices: AIPrices, defaults: UserDefaults = .standard, name: String = "onPhoneUsage", now: @escaping @Sendable () -> Date = { Date() }) {
        self.prices = prices
        self.defaults = defaults
        self.name = name
        self.now = now
        let decode = JSONDecoder()
        all = defaults.data(forKey: name).flatMap { try? decode.decode([Day].self, from: $0) } ?? []
        limit = defaults.data(forKey: name + "Cap").flatMap { try? decode.decode(Cap.self, from: $0) } ?? Cap()
    }

    var today: Day { lock.withLock { day() } }
    /// The last thirty days there was anything on, oldest first.
    var days: [Day] { lock.withLock { all } }

    var cap: Cap {
        get { lock.withLock { limit } }
        set {
            lock.withLock {
                limit = newValue
                defaults.set(try? JSONEncoder().encode(newValue), forKey: name + "Cap")
            }
        }
    }

    /// Before every request, each new try included: sets aside what it could come to and counts it, or says that
    /// the day's limit is reached. `output` is the most the answer itself may have. What some models think besides
    /// is not foreseen, so a day can end a little over; what it came to is counted all the same.
    func reserve(_ purpose: AIRequest.Purpose, model: String, input: Int, output: Int, searches: Int) throws -> Held {
        try lock.withLock {
            var one = day()
            let price = prices.price(model)
            let most = price?.cost(AIUsage(input: input, output: output, searches: searches)) ?? 0
            let room = limit.dollars * (purpose == .cards ? limit.cardsShare : 1)
            let full = price == nil ? one.unpriced >= limit.requests || one.dollars >= room
                : one.dollars + held.values.reduce(0, +) + most > room
            if full, limit.off != true { throw AIError(kind: .cap, message: "Hai raggiunto il limite IA di oggi. Puoi alzarlo nelle Impostazioni.") }
            one.requests += 1
            one.unpriced += price == nil ? 1 : 0
            keep(one)
            let made = Held(id: UUID(), purpose: purpose, price: price, most: most)
            held[made.id] = most
            return made
        }
    }

    /// The request is over: `used` is what is known to have been used, or nil when nothing came of it.
    func settle(_ one: Held, _ used: AIUsage?) {
        lock.withLock {
            held[one.id] = nil
            guard let used else { return }
            var today = day()
            today.used.input += used.input
            today.used.cached += used.cached
            today.used.output += used.output
            today.used.searches += used.searches
            today.guessed += used.guessed ? 1 : 0
            let cost = one.price?.cost(used) ?? 0
            today.dollars += cost
            today.by[one.purpose.rawValue, default: 0] += cost
            keep(today)
        }
    }

    /// One for the model on the phone.
    func free(_ purpose: AIRequest.Purpose) {
        lock.withLock {
            var one = day()
            one.onPhone = (one.onPhone ?? [:]).merging([purpose.rawValue: 1], uniquingKeysWith: +)
            keep(one)
        }
    }

    private func day() -> Day {
        let parts = Calendar(identifier: .gregorian).dateComponents([.year, .month, .day], from: now())
        let id = String(format: "%04d-%02d-%02d", parts.year ?? 0, parts.month ?? 0, parts.day ?? 0)
        return all.last { $0.day == id } ?? Day(day: id)
    }

    private func keep(_ one: Day) {
        all.removeAll { $0.day == one.day }
        all = Array((all + [one]).sorted { $0.day < $1.day }.suffix(Self.kept))
        defaults.set(try? JSONEncoder().encode(all), forKey: name)
    }
}
