import Foundation
#if canImport(UIKit)
import UIKit
#endif

/// Écran verrouillé ou autre app devant : iOS ferme une app qui occupe le processeur à plus de 80 % pendant une minute, et la musique
/// s'arrête net. L'analyse prend alors son temps ; à l'écran, elle va aussi vite que possible.
final class Pace {
    private static let lock = NSLock()
    private static var away = false
    static var hidden: Bool { lock.withLock { away } }
    static func set(_ value: Bool) { lock.withLock { away = value } }

    /// À appeler une fois, au démarrage du moteur.
    @MainActor static func watch() {
        #if canImport(UIKit)
        set(UIApplication.shared.applicationState == .background)
        for (name, value) in [(UIApplication.didEnterBackgroundNotification, true), (UIApplication.willEnterForegroundNotification, false)] {
            NotificationCenter.default.addObserver(forName: name, object: nil, queue: nil) { _ in set(value) }
        }
        #endif
    }

    private var since = Pace.spent
    /// Temps de calcul de ce fil.
    private static var spent: Double {
        var time = timespec()
        clock_gettime(CLOCK_THREAD_CPUTIME_ID, &time)
        return Double(time.tv_sec) + Double(time.tv_nsec) / 1e9
    }

    /// Un peu de calcul, le double de repos.
    func rest() {
        let used = Self.spent - since
        guard used > 0.05 else { return }
        if Self.hidden { Thread.sleep(forTimeInterval: min(1, used * 2)) }
        since = Self.spent
    }
}
