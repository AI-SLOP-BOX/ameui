#if os(iOS)
// Reference iOS LaunchScreen handoff adapter for AmeUI (#2615).
//
// Keeps a lightweight overlay matching `LaunchScreen.storyboard` visible until
// the first AmeUI frame is ready, then fades it out exactly once on the main
// thread. `hide()` is idempotent so the app can never get stuck on the splash.

import UIKit

public final class AmeSplashScreen {
    public static let shared = AmeSplashScreen()

    private var overlay: UIView?
    private var hidden = false

    /// Installs the overlay right after the window's root view appears.
    public func install(on window: UIWindow) {
        precondition(Thread.isMainThread, "splash installation must run on the main thread")
        if overlay != nil || hidden { return }
        let view = window.rootViewController?.view ?? window
        let splash = UIView(frame: view.bounds)
        splash.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        splash.backgroundColor = .systemBackground
        splash.isUserInteractionEnabled = true
        view.addSubview(splash)
        overlay = splash
    }

    public func hold() {
        precondition(Thread.isMainThread, "splash hold must run on the main thread")
        overlay?.isHidden = false
    }

    /// Main-thread safe, idempotent fade-out. Subsequent calls are no-ops.
    public func hide() {
        if !Thread.isMainThread {
            DispatchQueue.main.async { [weak self] in self?.hide() }
            return
        }
        guard !hidden else { return }
        hidden = true
        guard let overlay else { return }
        UIView.animate(
            withDuration: 0.2,
            animations: { overlay.alpha = 0.0 },
            completion: { _ in
                overlay.removeFromSuperview()
                self.overlay = nil
            }
        )
    }
}
#endif
