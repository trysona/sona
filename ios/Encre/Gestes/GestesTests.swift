import XCTest

/// Ce qu'une capture ne montre pas : ce qui se passe quand on touche ou qu'on glisse. Faux serveur, simulateur.
final class GestesTests: XCTestCase {
    private var app: XCUIApplication!

    override func setUp() {
        continueAfterFailure = false
        app = XCUIApplication()
        app.launchArguments = ["-sonaTab", "new"]
        app.launch()
    }

    /// Le titre d'une rangée, avec ou sans la description de sa flèche.
    private func header(_ title: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", title)).firstMatch
    }

    private var firstMenu: XCUIElement {
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Plus d'actions pour ")).firstMatch
    }

    private func shot(_ name: String) {
        guard let folder = ProcessInfo.processInfo.environment["CAPTURES"] else { return }
        try? XCUIScreen.main.screenshot().pngRepresentation.write(to: URL(fileURLWithPath: folder).appendingPathComponent("\(name).png"))
    }

    /// Fait défiler jusqu'à ce que la rangée soit au milieu de l'écran.
    private func reveal(_ element: XCUIElement) {
        XCTAssertTrue(app.staticTexts["Les meilleurs titres"].waitForExistence(timeout: 120), "la page ne s'ouvre pas")
        for _ in 0..<8 {
            if element.exists, element.frame.minY < app.frame.height * 0.55 { return }
            let from = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.7))
            from.press(forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.45)))
        }
        XCTAssertTrue(element.exists, "introuvable : \(app.debugDescription)")
    }

    private func opensPage(from title: String, shot name: String) {
        let button = header(title)
        reveal(button)
        shot("\(name)-avant")
        print("GESTES \(title) : cadre \(button.frame), touchable \(button.isHittable)")
        button.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.5)).tap()
        let opened = app.buttons["Lecture"].waitForExistence(timeout: 40)
        shot("\(name)-apres")
        XCTAssertTrue(opened, "« \(title) » n'ouvre rien : \(app.debugDescription)")
    }

    func testTitresDuMomentOuvreLeClassement() { opensPage(from: "Titres du moment", shot: "titres") }

    func testNouveautesDeLaSemaineOuvreLaPlaylist() { opensPage(from: "Nouveautés de la semaine", shot: "semaine") }

    func testToucherUnTitreLeLance() {
        reveal(header("Titres du moment"))
        let menu = firstMenu
        XCTAssertTrue(menu.waitForExistence(timeout: 20))
        let title = String(menu.label.dropFirst("Plus d'actions pour ".count))
        let frame = menu.frame
        app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 120, dy: frame.midY)).tap()
        let bottom = app.frame.height * 0.8
        let end = Date().addingTimeInterval(40)
        var playing = false
        while !playing, Date() < end {
            playing = app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", title)).allElementsBoundByIndex
                .contains { $0.frame.minY > bottom }
            sleep(1)
        }
        shot("lancer-apres")
        XCTAssertTrue(playing, "« \(title) » ne se lance pas : \(app.debugDescription)")
    }

    func testGlisserMontreLesTitresSuivants() {
        reveal(header("Titres du moment"))
        let menu = firstMenu
        XCTAssertTrue(menu.waitForExistence(timeout: 20))
        let title = menu.label
        let before = menu.frame
        let from = app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 280, dy: before.midY))
        from.press(forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 40, dy: before.midY)))
        let toast = app.staticTexts["Lu juste après"].waitForExistence(timeout: 2)
        shot("glisser-apres")
        XCTAssertFalse(toast, "glisser met encore le titre en file")
        let after = app.buttons[title]
        XCTAssertTrue(!after.exists || after.frame.minX < before.minX - 150, "la rangée n'a pas défilé : \(before) puis \(after.frame)")
    }
}
