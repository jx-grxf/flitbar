//! The texts of Flitbar in German. The English ones are in the code, where they are used.

use std::fmt::Display;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    English,
    German,
}

static IS_GERMAN: AtomicBool = AtomicBool::new(false);

pub fn choose(language: Language) {
    IS_GERMAN.store(language == Language::German, Ordering::Relaxed);
}

pub fn current() -> Language {
    if IS_GERMAN.load(Ordering::Relaxed) { Language::German } else { Language::English }
}

/// The text in the language of the user.
pub fn tr(text: &str) -> &str {
    if current() == Language::English { text } else { german(text).unwrap_or(text) }
}

/// Like `tr`, with a value for each `{}`.
pub fn fill(template: &str, values: &[&dyn Display]) -> String {
    let mut parts = tr(template).split("{}");
    let mut text = parts.next().unwrap_or_default().to_owned();
    for (part, value) in parts.zip(values) {
        text.push_str(&value.to_string());
        text.push_str(part);
    }
    text
}

pub fn german(text: &str) -> Option<&'static str> {
    GERMAN.iter().find(|(english, _)| *english == text).map(|(_, german)| *german)
}

const GERMAN: &[(&str, &str)] = &[
    ("Glass", "Glas"),
    ("Windows colour", "Windows-Farbe"),
    ("Compact", "Kompakt"),
    ("Look: Glass", "Aussehen: Glas"),
    ("Look: Neutral", "Aussehen: Windows-Farbe"),
    ("Look: Compact", "Aussehen: Kompakt"),
    ("Open with just the search bar", "Nur mit der Suchleiste öffnen"),
    ("Open with most used below the bar", "Mit häufig Benutztem öffnen"),
    ("Start with Windows: on", "Mit Windows starten: an"),
    ("Start with Windows: off", "Mit Windows starten: aus"),
    ("What Flitbar can do", "Was Flitbar kann"),
    ("Clipboard history", "Zwischenablage-Verlauf"),
    ("With Flitbar \u{2026}", "Mit Flitbar \u{2026}"),
    ("Right click menu: on", "Rechtsklick-Menü: an"),
    ("Right click menu: off", "Rechtsklick-Menü: aus"),
    ("Show this in the right click menu too", "Das auch im Rechtsklick-Menü zeigen"),
    ("Just asked once", "Frage kommt nur einmal"),
    (
        "Right click a file, then \u{201C}With Flitbar\u{201D}",
        "Rechtsklick auf eine Datei, dann \u{201E}Mit Flitbar\u{201C}",
    ),
    ("Flitbar is no longer in the right click menu", "Flitbar ist nicht mehr im Rechtsklick-Menü"),
    ("Right click menu: {}", "Rechtsklick-Menü: {}"),
    ("Show in the right click menu", "Im Rechtsklick-Menü zeigen"),
    (
        "\u{201C}With Flitbar\u{201D} for files and folders. May be below \u{201C}Show more options\u{201D}",
        "\u{201E}Mit Flitbar\u{201C}, eventuell unter \u{201E}Weitere Optionen anzeigen\u{201C}",
    ),
    ("Clear clipboard history", "Zwischenablage-Verlauf leeren"),
    ("The clipboard history is empty now", "Der Zwischenablage-Verlauf ist jetzt leer"),
    ("Remove this entry", "Diesen Eintrag entfernen"),
    ("Remove all pictures", "Alle Bilder entfernen"),
    ("Clear the history", "Verlauf leeren"),
    ("Clear it and switch it off", "Leeren und ausschalten"),
    ("Open the shelf", "Ablage öffnen"),
    ("Index files again", "Dateien neu einlesen"),
    ("Flitbar Settings", "Flitbar-Einstellungen"),
    ("Replace Windows search", "Windows-Suche ersetzen"),
    ("Quit Flitbar", "Flitbar beenden"),
    ("Open", "Öffnen"),
    ("Run", "Ausführen"),
    ("Copy", "Kopieren"),
    ("Paste", "Einfügen"),
    ("Switch", "Wechseln"),
    ("Switch on", "Einschalten"),
    ("Keep", "Ablegen"),
    ("Check", "Nachsehen"),
    ("Create", "Erstellen"),
    ("Close it", "Schließen"),
    ("End process", "Prozess beenden"),
    ("Open browser", "Browser öffnen"),
    ("Open in terminal", "Im Terminal öffnen"),
    ("Open folder", "Ordner öffnen"),
    ("Open in editor", "Im Editor öffnen"),
    ("Open in VS Code", "In VS Code öffnen"),
    ("Copy path", "Pfad kopieren"),
    ("Show in Explorer", "Im Explorer zeigen"),
    ("Put left", "Nach links"),
    ("Put right", "Nach rechts"),
    ("Run as administrator", "Als Administrator starten"),
    ("Press again", "Nochmal drücken"),
    ("Press again to end it", "Nochmal drücken zum Beenden"),
    ("Press again to close it", "Nochmal drücken zum Schließen"),
    ("Search the web for “{}”", "Im Web nach „{}“ suchen"),
    ("Nothing found", "Nichts gefunden"),
    ("Windows settings", "Windows-Einstellungen"),
    ("Remember what you copy", "Merken, was du kopierst"),
    ("Only until Flitbar ends, never on the disk", "Nur bis Flitbar endet, nie auf der Platte"),
    ("What you copy appears here: text, files, pictures", "Was du kopierst, steht hier: Text, Dateien, Bilder"),
    ("Picture, {} × {}", "Bild, {} × {}"),
    ("Link", "Link"),
    ("Path", "Pfad"),
    ("Text", "Text"),
    ("Paste the path", "Pfad einfügen"),
    ("Apps", "Apps"),
    ("Commands", "Befehle"),
    ("Copied", "Kopiert"),
    ("Windows", "Fenster"),
    ("Convert", "Umrechnen"),
    ("Search apps", "Apps suchen"),
    ("Search files and folders", "Dateien und Ordner suchen"),
    ("Search Windows settings", "Windows-Einstellungen suchen"),
    ("What should happen?", "Was soll passieren?"),
    ("Search what you copied", "Kopiertes suchen"),
    ("Go to an open window", "Zu einem offenen Fenster"),
    ("Search projects", "Projekte suchen"),
    ("Calculate or convert, like 10 km in miles", "Rechnen oder umrechnen, etwa 10 km in Meilen"),
    ("Try it", "Ausprobieren"),
    ("Type the name of a file or folder", "Tippe den Namen einer Datei oder eines Ordners"),
    ("No window is open", "Kein Fenster ist offen"),
    ("Try 10 km in miles, 20 c or 3 * 4", "Versuch 10 km in Meilen, 20 c oder 3 * 4"),
    ("Calculate", "Rechnen"),
    ("Length", "Länge"),
    ("Temperature", "Temperatur"),
    ("Weight", "Gewicht"),
    ("Data size", "Datenmenge"),
    ("Colour", "Farbe"),
    ("Time in seconds since 1970", "Zeit in Sekunden seit 1970"),
    ("Choose which ones. Tab goes through them", "Such dir aus, welche. Tab geht sie durch"),
    ("Kinds below the bar", "Filter unter dem Suchfeld"),
    (
        "Tab or a click searches only apps, files, settings and more",
        "Tab oder Klick: nur Apps, Dateien, Einstellungen und mehr",
    ),
    ("Only programs", "Nur Programme"),
    ("Only files and folders", "Nur Dateien und Ordner"),
    ("Start {}", "{} starten"),
    ("App", "App"),
    ("Window", "Fenster"),
    ("Window of {}", "Fenster von {}"),
    ("{} lines", "{} Zeilen"),
    ("No program uses it", "Kein Programm benutzt sie"),
    ("Uses it", "Benutzt sie"),
    ("Uses it, belongs to Windows", "Benutzt sie, gehört zu Windows"),
    ("New UUID", "Neue UUID"),
    ("Seconds since 1970, now", "Sekunden seit 1970, jetzt"),
    ("Decimal", "Dezimal"),
    ("Hexadecimal", "Hexadezimal"),
    ("Binary", "Binär"),
    ("Decoded Base64", "Base64 entschlüsselt"),
    ("URL text", "URL-Text"),
    ("Decoded URL text", "URL-Text entschlüsselt"),
    ("Formatted JSON", "JSON formatiert"),
    ("No open ports", "Keine offenen Ports"),
    ("Nothing listens on port {}", "Nichts lauscht auf Port {}"),
    ("System process", "Systemprozess"),
    ("{} changed", "{} geändert"),
    ("{} to push", "{} zu pushen"),
    ("{} to pull", "{} zu pullen"),
    ("Settings: {}", "Einstellungen: {}"),
    (
        "Another app uses {}. Type “settings” to choose a different hotkey",
        "Eine andere App benutzt {}. Tippe „settings“ für eine andere Tastenkombination",
    ),
    ("Another app uses {}", "Eine andere App benutzt {}"),
    ("Flitbar {} is here", "Flitbar {} ist da"),
    ("What to do with {}?", "{}: Was soll passieren?"),
    ("Search apps, projects and files", "Apps, Projekte und Dateien suchen"),
    ("Search apps and projects", "Apps und Projekte suchen"),
    ("Ended the process on port {}", "Prozess auf Port {} beendet"),
    ("Port {} is already free", "Port {} ist schon frei"),
    ("Asking Windows", "Windows wird gefragt"),
    (
        "Reading your drives again. You can go on searching",
        "Deine Laufwerke werden neu eingelesen. Du kannst weitersuchen",
    ),
    ("Flitbar now starts with Windows", "Flitbar startet jetzt mit Windows"),
    ("Flitbar no longer starts with Windows", "Flitbar startet nicht mehr mit Windows"),
    ("Start with Windows: {}", "Mit Windows starten: {}"),
    ("{} did not finish", "{} wurde nicht fertig"),
    ("{} is already small", "{} ist schon klein"),
    ("{} small", "{} klein"),
    ("Pictures", "Bilder"),
    ("Archive", "Archiv"),
    ("Open Flitbar", "Flitbar öffnen"),
    ("Settings", "Einstellungen"),
    ("Quit", "Beenden"),
    (
        "This is the portable Flitbar. Please download the new one from GitHub",
        "Das ist das portable Flitbar. Bitte lade das neue von GitHub",
    ),
    (
        "The download is damaged and was not installed. Please try again",
        "Der Download ist beschädigt und wurde nicht installiert. Bitte versuch es nochmal",
    ),
    ("There is no folder for the download", "Es gibt keinen Ordner für den Download"),
    ("GitHub cannot be reached ({})", "GitHub ist nicht erreichbar ({})"),
    (
        "GitHub answered with error {}. Please try again later",
        "GitHub meldet Fehler {}. Bitte versuch es später nochmal",
    ),
    ("GitHub sent more than expected", "GitHub hat mehr geschickt als erwartet"),
    ("Windows cannot tell right now", "Windows weiß es gerade nicht"),
    ("{} is already closed", "{} ist schon geschlossen"),
    (
        "{} is still open. It may be asking about unsaved work",
        "{} ist noch offen. Vielleicht fragt es nach ungespeicherter Arbeit",
    ),
    ("This file cannot be read", "Diese Datei lässt sich nicht lesen"),
    ("This file is only in the cloud", "Diese Datei liegt nur in der Cloud"),
    ("No preview for this kind of file", "Keine Vorschau für diese Art von Datei"),
    ("This folder cannot be read", "Dieser Ordner lässt sich nicht lesen"),
    ("This folder is empty", "Dieser Ordner ist leer"),
    (
        "{}: install the free HEIF Image Extensions from the Microsoft Store first",
        "{}: Installiere zuerst die kostenlosen HEIF-Bilderweiterungen aus dem Microsoft Store",
    ),
    ("{}: Windows cannot read this kind of picture", "{}: Windows kann diese Art von Bild nicht lesen"),
    ("Explorer does not start: {}", "Der Explorer startet nicht: {}"),
    (
        "The taskbar could not restart: {}. Signing out and in does the same",
        "Die Taskleiste konnte nicht neu starten: {}. Ab- und wieder Anmelden hilft auch",
    ),
    ("{} items", "{} Elemente"),
    ("{} of {}", "{} von {}"),
    ("Done", "Fertig"),
    ("Update now", "Jetzt aktualisieren"),
    ("Later", "Später"),
    ("Shelf", "Ablage"),
    ("Drop files here", "Dateien hier ablegen"),
    ("Drag all {}", "Alle {} ziehen"),
    ("Make smaller", "Verkleinern"),
    ("Convert to JPG", "In JPG umwandeln"),
    ("Convert to PNG", "In PNG umwandeln"),
    ("Save as PDF", "Als PDF speichern"),
    ("Extract", "Entpacken"),
    ("Put on shelf", "In die Ablage legen"),
    ("Compress to ZIP", "Als ZIP packen"),
    ("Who uses this?", "Wer benutzt das?"),
    ("Good for sending", "Gut zum Verschicken"),
    ("Opens everywhere", "Geht überall auf"),
    ("Without loss", "Ohne Verlust"),
    ("One page per picture", "Eine Seite pro Bild"),
    ("Into a new folder", "In einen neuen Ordner"),
    ("To drag it out elsewhere", "Um sie woanders herauszuziehen"),
    ("If it cannot be deleted or renamed", "Wenn sie sich nicht löschen oder umbenennen lässt"),
    ("Bluetooth", "Bluetooth"),
    ("Wi-Fi", "WLAN"),
    ("Network", "Netzwerk"),
    ("VPN", "VPN"),
    ("Sound", "Ton"),
    ("Display", "Bildschirm"),
    ("Night light", "Nachtmodus"),
    ("Notifications", "Benachrichtigungen"),
    ("Power and battery", "Energie und Akku"),
    ("Storage", "Speicher"),
    ("Installed apps", "Installierte Apps"),
    ("Startup apps", "Autostart-Apps"),
    ("Default apps", "Standard-Apps"),
    ("Windows Update", "Windows Update"),
    ("Wallpaper", "Hintergrundbild"),
    ("Colours", "Farben"),
    ("Mouse", "Maus"),
    ("Language and keyboard", "Sprache und Tastatur"),
    ("Printers", "Drucker"),
    ("Date and time", "Datum und Uhrzeit"),
    ("Microphone access", "Mikrofonzugriff"),
    ("Camera access", "Kamerazugriff"),
    ("Sign-in options", "Anmeldeoptionen"),
    ("Windows Security", "Windows-Sicherheit"),
    ("Game Mode", "Spielmodus"),
    ("About this PC", "Über diesen PC"),
    ("Switch dark mode", "Dunkelmodus umschalten"),
    ("Empty Recycle Bin", "Papierkorb leeren"),
    ("Lock", "Sperren"),
    ("Sleep", "Energie sparen"),
    ("Restart", "Neu starten"),
    ("Shut down", "Herunterfahren"),
    ("Press the new keys", "Drück die neuen Tasten"),
    (
        "Use Ctrl, Alt or Win together with a letter, a digit, Space or an F key",
        "Nimm Strg, Alt oder Win mit Buchstabe, Ziffer, Leertaste oder F-Taste",
    ),
    ("Show what you use most", "Zeigen, was du oft benutzt"),
    ("Below the empty search bar", "Unter der leeren Suchleiste"),
    ("USB drive ({})", "USB-Laufwerk ({})"),
    ("Local disk ({})", "Lokaler Datenträger ({})"),
    ("Starts in a moment", "Startet gleich"),
    ("Can be unplugged, off unless you want it", "Abziehbar, nur an, wenn du es willst"),
    ("Not searched", "Wird nicht durchsucht"),
    ("Waiting for its turn", "Wartet, bis es dran ist"),
    ("Indexing, {} so far", "Wird eingelesen, bisher {}"),
    ("{} files and folders", "{} Dateien und Ordner"),
    ("Cannot be read", "Lässt sich nicht lesen"),
    ("File search is off", "Dateisuche ist aus"),
    ("Up to date, {} files and folders", "Aktuell, {} Dateien und Ordner"),
    ("Next", "Weiter"),
    ("Welcome to Flitbar", "Willkommen bei Flitbar"),
    ("Apps, files and projects, a few letters away.", "Apps, Dateien und Projekte, nur ein paar Buchstaben entfernt."),
    (
        "Press these keys anywhere to open it. Click them to choose others.",
        "Diese Tasten öffnen es überall. Klick darauf, um andere zu wählen.",
    ),
    ("Choose your look", "Wähle dein Aussehen"),
    ("You can change it at any time in the settings.", "Du kannst es jederzeit in den Einstellungen ändern."),
    ("Find your files too?", "Auch deine Dateien finden?"),
    (
        "Flitbar remembers the names of your files, not what is in them.\nEverything stays on this PC.",
        "Flitbar merkt sich die Namen deiner Dateien, nicht den Inhalt.\nAlles bleibt auf diesem PC.",
    ),
    ("Index now", "Jetzt einlesen"),
    ("Uses the full speed of your PC for a moment", "Nutzt kurz die volle Leistung deines PCs"),
    ("Index in the background", "Im Hintergrund einlesen"),
    ("Takes longer, you will not notice it", "Dauert länger, du merkst nichts davon"),
    ("Not now", "Nicht jetzt"),
    ("You can switch it on later in the settings", "Du kannst es später in den Einstellungen einschalten"),
    ("Skip", "Überspringen"),
    ("You are ready", "Alles bereit"),
    ("Press {} and type the first letters of what you want.", "Drück {} und tippe die ersten Buchstaben."),
    ("So it is there when you need it", "Damit es da ist, wenn du es brauchst"),
    ("Start with Windows", "Mit Windows starten"),
    ("Type “settings” in Flitbar to come back here.", "Tippe „settings“ in Flitbar, um hierher zurückzukommen."),
    ("Back", "Zurück"),
    ("General", "Allgemein"),
    ("Features", "Funktionen"),
    ("Look", "Aussehen"),
    ("Files", "Dateien"),
    ("Taskbar", "Taskleiste"),
    ("About", "Über"),
    ("Light or dark follows the Windows setting.", "Hell oder dunkel folgt der Windows-Einstellung."),
    ("Hotkey", "Tastenkombination"),
    ("Start", "Start"),
    ("Language", "Sprache"),
    (
        "Next to the clock. Windows may hide it behind the arrow",
        "Neben der Uhr. Windows versteckt es eventuell hinter dem Pfeil",
    ),
    ("Show an icon", "Symbol anzeigen"),
    ("For developers", "Für Entwickler"),
    ("Projects open in VS Code. Set another editor here", "Projekte öffnen in VS Code. Hier geht ein anderer Editor"),
    ("Settings file", "Einstellungsdatei"),
    ("Edit", "Bearbeiten"),
    ("Windows search", "Windows-Suche"),
    ("Makes room for Flitbar. Off brings it back", "Macht Platz für Flitbar. Aus bringt es zurück"),
    ("Hide its button", "Suchfeld ausblenden"),
    (
        "Win+Shift+S for screenshots then needs a running Flitbar too",
        "Win+Shift+S für Screenshots braucht dann auch ein laufendes Flitbar",
    ),
    ("Win+S opens Flitbar", "Win+S öffnet Flitbar"),
    ("Win+S changes when the taskbar restarts", "Win+S ändert sich, wenn die Taskleiste neu startet"),
    (
        "It is gone for a moment and folder windows may close. Or sign out later",
        "Sie ist kurz weg, Ordnerfenster gehen eventuell zu. Oder später abmelden",
    ),
    ("Flitbar in the taskbar", "Flitbar in der Taskleiste"),
    (
        "Right click the Flitbar icon in the taskbar now and choose “Pin to taskbar”.\nWindows leaves that to you. From then on one click opens the search.",
        "Rechtsklick auf das Flitbar-Symbol in der Taskleiste, dann „An Taskleiste anheften“.\nDas erlaubt Windows nur dir selbst. Danach öffnet ein Klick die Suche.",
    ),
    ("Stable", "Stabil"),
    ("Beta", "Beta"),
    ("Updates", "Updates"),
    ("See if there is a newer version", "Schau, ob es eine neuere Version gibt"),
    ("Check for updates", "Nach Updates suchen"),
    ("Looking for updates", "Updates werden gesucht"),
    ("Beta channel", "Beta-Kanal"),
    ("Stable channel", "Stabiler Kanal"),
    ("You have the newest version", "Du hast die neueste Version"),
    ("Check again", "Nochmal suchen"),
    ("{} MB. Flitbar restarts by itself", "{} MB. Flitbar startet von selbst neu"),
    ("See what is new", "Schau, was neu ist"),
    ("Show", "Ansehen"),
    ("You have {}", "Du hast {}"),
    ("{} MB", "{} MB"),
    ("Flitbar {}", "Flitbar {}"),
    ("Flitbar restarts in a moment", "Flitbar startet gleich neu"),
    ("Close", "Schließen"),
    ("Getting the new version", "Die neue Version wird geladen"),
    ("That did not work", "Das hat nicht geklappt"),
    ("Try again", "Nochmal versuchen"),
    ("Tested, for everyone", "Getestet, für alle"),
    ("New things first", "Neues zuerst"),
    ("Once a day. Nothing is installed without your click", "Einmal am Tag. Ohne deinen Klick wird nichts installiert"),
    ("Look for updates", "Nach Updates sehen"),
    ("Report a bug", "Fehler melden"),
    ("What's new", "Was ist neu"),
    ("Welcome", "Willkommen"),
    (
        "No tracking, no account. Open source under the MIT license.",
        "Kein Tracking, kein Konto. Open Source unter der MIT-Lizenz.",
    ),
    ("Search files", "Dateien durchsuchen"),
    ("Names only, and they stay on this PC", "Nur Namen, und sie bleiben auf diesem PC"),
    ("Drives", "Laufwerke"),
    ("Left out", "Ausgelassen"),
    (
        "Folders with these names or paths are never searched.",
        "Ordner mit diesen Namen oder Pfaden werden nie durchsucht.",
    ),
    ("Remove", "Entfernen"),
    ("Leave out a folder…", "Ordner auslassen…"),
    ("Back to the default list", "Zurück zur Standardliste"),
    ("Index again", "Neu einlesen"),
    ("Change", "Ändern"),
    ("Tools for selected files", "Werkzeuge für markierte Dateien"),
    ("Smaller pictures, JPG, PNG, PDF, ZIP and extract", "Bilder verkleinern, JPG, PNG, PDF, ZIP und entpacken"),
    ("What to do with holiday.heic?", "Was tun mit urlaub.heic?"),
    ("Collect files, then drag them out anywhere", "Dateien sammeln und überall herausziehen"),
    ("shelf", "ablage"),
    ("report.pdf", "bericht.pdf"),
    ("On the shelf", "In der Ablage"),
    ("~\\Pictures", "~\\Bilder"),
    ("holiday.jpg", "urlaub.jpg"),
    ("Preview", "Vorschau"),
    ("The right arrow key shows a picture, a PDF or text", "Pfeil rechts zeigt Bild, PDF oder Text"),
    ("holiday", "urlaub"),
    ("→ shows it", "→ zeigt es"),
    ("holiday list.txt", "urlaub liste.txt"),
    ("~\\Documents", "~\\Documents"),
    ("Who uses this file?", "Wer benutzt diese Datei?"),
    ("Finds the program when a file cannot be deleted", "Findet das Programm, wenn sich etwas nicht löschen lässt"),
    ("who uses", "wer benutzt"),
    ("Microsoft Word", "Microsoft Word"),
    ("Uses it, close it", "Schließen"),
    (
        "Text, files, pictures. Until Flitbar ends, never on the disk",
        "Text, Dateien, Bilder. Nur bis Flitbar endet, nie auf der Platte",
    ),
    ("clip", "clip"),
    ("See you at eight!", "Bis um acht!"),
    ("https://github.com/jx-grxf/flitbar", "https://github.com/jx-grxf/flitbar"),
    ("3 lines", "3 Zeilen"),
    ("Open windows", "Offene Fenster"),
    (
        "Go to a window, or put it left with Ctrl and right with Shift",
        "Zum Fenster, mit Strg nach links, mit Shift nach rechts",
    ),
    ("fire", "fire"),
    ("Flitbar on GitHub", "Flitbar auf GitHub"),
    ("Window of firefox", "Fenster von firefox"),
    ("Firefox", "Firefox"),
    ("Bluetooth, sound, dark mode, lock, restart and more", "Bluetooth, Ton, Dunkelmodus, Sperren, Neustart und mehr"),
    ("blue", "blue"),
    ("Calculator", "Rechner"),
    ("Just type. Enter copies the result", "Einfach tippen. Enter kopiert das Ergebnis"),
    ("(3,5+2)*12", "(3,5+2)*12"),
    ("66", "66"),
    ("Web search", "Websuche"),
    ("Always the last row, never in the way", "Immer die letzte Zeile, nie im Weg"),
    ("weather vienna", "wetter wien"),
    ("Search the web for “weather vienna”", "Im Web nach „wetter wien“ suchen"),
    ("Projects", "Projekte"),
    ("Git repositories with their branch. run starts one", "Git-Repos mit ihrem Branch. run startet eins"),
    ("run flit", "run flit"),
    ("Start flitbar", "flitbar starten"),
    ("cargo run", "cargo run"),
    ("flitbar", "flitbar"),
    ("main, 2 changed", "main, 2 geändert"),
    ("Ports", "Ports"),
    ("Type a colon and a number to see who holds it", "Doppelpunkt und Zahl zeigen, wer ihn belegt"),
    (":3000", ":3000"),
    ("3000   node.exe", "3000   node.exe"),
    ("Colours and conversions", "Farben und Umrechnungen"),
    ("10 km in miles, #ff8a45, uuid, b64, url, json, sha256", "10 km in Meilen, #ff8a45, uuid, b64, url, json, sha256"),
    ("#ff8a45", "#ff8a45"),
];

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// The texts in `tr("…")` and `fill("…")`, without the tests.
    fn used(source: &str) -> Vec<String> {
        let source = source.split("#[cfg(test)]").next().unwrap_or_default();
        let mut found = Vec::new();
        for call in ["tr(", "fill("] {
            for (at, _) in source.match_indices(call) {
                let named = source[..at].ends_with(|before: char| before.is_alphanumeric() || before == '_');
                let Some(text) = source[at + call.len()..].trim_start().strip_prefix('"') else { continue };
                if named {
                    continue;
                }
                let mut end = 0;
                while !text[end..].starts_with('"') {
                    end +=
                        if text[end..].starts_with('\\') { 2 } else { text[end..].chars().next().unwrap().len_utf8() };
                }
                let text = text[..end].replace("\\u{201C}", "\u{201C}").replace("\\u{201D}", "\u{201D}");
                let text = text.replace("\\u{2026}", "\u{2026}").replace("\\n", "\n");
                // A backslash at the end of a line joins it with the next one.
                let mut lines = text.split("\\\n");
                let first = lines.next().unwrap_or_default().to_owned();
                found.push(lines.fold(first, |text, line| text + line.trim_start()));
            }
        }
        found
    }

    #[test]
    fn every_text_has_a_translation() {
        let mut missing = Vec::new();
        let mut folders = vec![
            Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../flitbar/src"),
        ];
        let mut count = 0;
        while let Some(folder) = folders.pop() {
            for path in std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path()) {
                if path.is_dir() {
                    folders.push(path);
                } else {
                    let texts = used(&std::fs::read_to_string(&path).unwrap());
                    count += texts.len();
                    missing.extend(texts.into_iter().filter(|text| german(text).is_none()));
                }
            }
        }
        assert!(count > 100, "only {count} texts found");
        assert_eq!(missing, Vec::<String>::new());
    }

    #[test]
    fn translations_keep_the_gaps_and_come_once() {
        for (index, (english, german)) in GERMAN.iter().enumerate() {
            assert_eq!(english.matches("{}").count(), german.matches("{}").count(), "{english}");
            assert!(GERMAN[index + 1..].iter().all(|(other, _)| other != english), "{english} is there twice");
        }
    }

    #[test]
    fn gaps_are_filled_in_order() {
        assert_eq!(fill("{} of {}", &[&1, &"{}"]), "1 of {}");
        assert_eq!(fill("plain", &[]), "plain");
    }
}
