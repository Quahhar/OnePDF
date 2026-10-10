/**
 * What the German pages say: the home page, every tool's page and the FAQ
 * (pages.ts, `SiteText`). The same claims as the English pages, no more.
 * `[[…]]` is price wording (site.ts, `priced`). Sie, as the app speaks. A
 * tool's `action` ends "So können Sie …" and "Warum Sie mit OnePDF … sollten".
 */

import type { SiteText } from "../pages";

/** "Is my file uploaded?", the same words for every tool, as in English (pages.ts, `uploadAnswer`). */
const upload =
  "Nur wenn Sie sich anmelden. Ohne Anmeldung öffnet OnePDF Ihre Datei in Ihrem Browser auf Ihrem eigenen Gerät, und sie wird auf keinen Server hochgeladen. Mit einem TensorActivity-Konto angemeldet, werden die Dateien, die Sie öffnen, auch verschlüsselt in Ihrem Konto gespeichert, damit Sie sie auf jedem Gerät haben, auf dem Sie sich anmelden.";

export const text: SiteText = {
  home: {
    title: "OnePDF – PDF-Editor und Konverter[[ kostenlos]], ohne Upload",
    description:
      "PDFs[[ kostenlos]] im Browser bearbeiten, umwandeln, zusammenfügen, komprimieren, unterschreiben und per OCR erkennen. PDF in Word, Excel, PowerPoint und zurück.",
    h1: "[[Kostenloser ]]PDF-Editor und Konverter, der auf Ihrem Gerät arbeitet",
    lead: "Bearbeiten Sie den Text eines PDFs, wandeln Sie es in Word, Excel und PowerPoint um und zurück, fügen Sie zusammen, teilen, komprimieren, unterschreiben, schwärzen und erkennen Sie Scans. Alles läuft in Ihrem Browser, auf Ihrem eigenen Computer oder Handy, ohne Installation und ohne Registrierung.",
    reasons: [
      {
        title: "Ihre Dateien bleiben bei Ihnen",
        body: "Die OnePDF-Engine läuft in Ihrem Browser, ein PDF wird also auf Ihrem eigenen Gerät geöffnet, bearbeitet und gespeichert. Ohne Anmeldung wird nichts auf einen Server hochgeladen: sicher für Verträge, Kontoauszüge, Arztbriefe und alles, was Sie keiner Website überlassen würden.",
      },
      {
        title: "Den vorhandenen Text bearbeiten",
        body: "Klicken Sie auf einen Absatz, um ihn in Schrift, Größe und Farbe des Dokuments neu zu schreiben, oder ziehen Sie ihn an eine andere Stelle. Es ändern sich die Wörter selbst, kein weißes Kästchen darüber.",
      },
      {
        title: "Umwandlungen, die bearbeitbar bleiben",
        body: "PDF in Word ergibt echte Absätze, PDF in Excel echte Zahlen in Zeilen und Spalten, PDF in PowerPoint verschiebbare Textfelder. Word, Excel, PowerPoint, Bilder und Text werden genauso leicht zu PDFs.",
      },
      {
        title: "Aus Scans wird Text",
        body: "Die Texterkennung in rund 50 Sprachen läuft ebenfalls auf Ihrem Gerät, so wird aus einer gescannten oder fotografierten Seite Text, den Sie durchsuchen, kopieren, bearbeiten und umwandeln können.",
      },
      {
        title: "Schwärzen, das wirklich entfernt",
        body: "Schwärzen löscht die Wörter und Bilder unter jedem Feld aus der Datei und baut sie neu auf, sodass das Geschwärzte weder kopiert noch gesucht noch aus einer früheren Version wiederhergestellt werden kann.",
      },
      {
        title: "Läuft überall, fügt nichts hinzu",
        body: "Jeder moderne Browser unter Windows, Mac, Linux, ChromeOS, Android oder iPhone. Ihren Dateien wird kein Wasserzeichen hinzugefügt, und einmal geladen, öffnet sich OnePDF auch ohne Verbindung wieder.",
      },
    ],
  },
  categories: {
    "Convert from PDF": "PDF umwandeln",
    "Convert to PDF": "In PDF umwandeln",
    "Edit & sign": "Bearbeiten und unterschreiben",
    Organize: "Organisieren",
    "Security & scans": "Sicherheit und Scans",
  },
  faq: {
    name: "Häufige Fragen",
    title: "Häufige Fragen zu OnePDF | OnePDF",
    description:
      "Antworten zu OnePDF und jedem Werkzeug: Uploads und Datenschutz, Text in PDFs bearbeiten, umwandeln, zusammenfügen, komprimieren, unterschreiben und OCR.",
    h1: "Häufige Fragen",
    about: "Über OnePDF",
    free: {
      q: "Ist OnePDF kostenlos?",
      a: "Ja. Jedes Werkzeug auf dieser Website funktioniert in Ihrem Browser ohne Konto und ohne Registrierung, und es wird nichts berechnet.",
    },
    general: [
      {
        q: "Werden meine Dateien auf einen Server hochgeladen?",
        a: "Nein. OnePDF läuft in Ihrem Browser, Ihre Dateien werden also auf Ihrem eigenen Gerät geöffnet, bearbeitet und umgewandelt. Von jeder geöffneten Datei wird eine Kopie in diesem Browser behalten, damit Sie sie unter „Zuletzt“ wieder öffnen können; Sie können sie jederzeit entfernen.",
      },
      {
        q: "Kann ich den vorhandenen Text in einem PDF bearbeiten?",
        a: "Ja. Klicken Sie auf einen Absatz, um ihn in der Schrift des Dokuments neu zu schreiben, oder ziehen Sie ihn, um ihn zu verschieben. Für eine gescannte Seite führen Sie zuerst die OCR aus.",
      },
      {
        q: "Welche Formate kann OnePDF umwandeln?",
        a: "PDF in Word (.docx), Excel (.xlsx), PowerPoint (.pptx), JPG, PNG, reinen Text und Markdown sowie Word, Excel (.xlsx, .xls, .ods), PowerPoint, JPG, PNG, Text und Markdown in PDF.",
      },
    ],
  },
  tools: {
    "pdf-to-word": {
      name: "PDF in Word",
      action: "PDF in Word umwandeln",
      title: "PDF in Word umwandeln[[ – kostenlos]], bearbeitbares DOCX | OnePDF",
      description:
        "Wandeln Sie PDF[[ kostenlos]] in ein bearbeitbares Word-Dokument um. Schriften, Größen, Farben und Layout bleiben erhalten. Ohne Upload, ohne Registrierung.",
      h1: "PDF in Word umwandeln",
      lead: "Machen Sie aus einem PDF eine .docx, die Sie in Word, Google Docs oder LibreOffice bearbeiten können.",
      cta: "PDF auswählen",
      steps: [
        { title: "PDF auswählen", body: "Wählen Sie es aus oder legen Sie es irgendwo auf dieser Seite ab. Es öffnet sich in Ihrem Browser." },
        { title: "In Word umwandeln", body: "Word ist im Bereich Umwandeln schon ausgewählt. Klicken Sie auf Umwandeln." },
        { title: ".docx speichern", body: "Die Word-Datei wird auf Ihrem Gerät gespeichert, bereit zum Öffnen und Bearbeiten." },
      ],
      about: [
        "Ein PDF weiß nicht, wie es geschrieben wurde. Es hält nur fest, wo jedes Stück Text auf der Seite gezeichnet wurde: keine Absätze, keine Spalten, keine Formatvorlagen. Damit Sie ein Word-Dokument bekommen, mit dem Sie arbeiten können, setzt OnePDF aus diesen Positionen wieder Absätze zusammen, ermittelt Schrift, Größe und Farbe jedes Textstücks und schreibt jede Seite als Abschnitt einer .docx in der Größe der Seite.",
        "Die Umwandlung geschieht in Ihrem Browser, Verträge, Lebensläufe und Kontoauszüge werden also umgewandelt, ohne irgendwohin geschickt zu werden. Eine gescannte Seite hat keinen lesbaren Text, bis er erkannt ist: Führen Sie zuerst die OCR aus, dann werden ihre Wörter wie alle anderen umgewandelt.",
      ],
      features: [
        { title: "Formatierung bleibt", body: "Jeder Absatz behält Schrift, Größe, Farbe, Fett, Kursiv, Unterstreichung und Ausrichtung und bleibt an seiner Stelle auf der Seite." },
        { title: "Ein Abschnitt pro Seite", body: "Jede Seite wird ein Word-Abschnitt in ihrer eigenen Größe, gemischte A4-, Letter- und Querformatseiten bleiben also, wie sie waren." },
        { title: "Spalten und Tabellen nebeneinander", body: "Text, der nebeneinander stand (zwei Spalten, Tabellenzellen, eine Beschriftung neben ihrem Wert), kommt in eine rahmenlose Tabelle und bleibt bearbeitbar." },
        { title: "Auch Scans", body: "Führen Sie bei einem gescannten PDF zuerst die OCR aus, dann werden die erkannten Wörter zu echtem, bearbeitbarem Text." },
      ],
      faq: [
        { q: "Ist die Word-Datei bearbeitbar?", a: "Ja. Der Text kommt als echte Word-Absätze heraus, nicht als Bilder von Text, Sie können ihn also neu schreiben, umformatieren und neu umbrechen." },
        { q: "Sieht es genau aus wie das PDF?", a: "Sehr ähnlich. Ein PDF hält fest, wo jede Zeile gezeichnet wurde, nicht wie das Dokument aufgebaut war, das Layout wird also aus der Seite rekonstruiert. Schriften, die Sie nicht haben, ersetzt Word durch ähnliche, und gezeichnete Linien und Formen werden ausgelassen; der Konverter sagt Ihnen, wenn er etwas auslässt." },
        { q: "Kann ich ein gescanntes PDF in Word umwandeln?", a: "Ja. Öffnen Sie es, führen Sie über die Werkzeugliste die OCR aus, um die Wörter zu erkennen, und wandeln Sie es dann um. Ohne OCR wird eine gescannte Seite als Bild übernommen." },
        { q: "Wird mein PDF hochgeladen?", a: upload },
        { q: "Funktioniert es mit Google Docs und LibreOffice?", a: "Ja. Das Ergebnis ist eine normale .docx-Datei, die Word, Google Docs, Pages und LibreOffice öffnen." },
      ],
    },
    "pdf-to-excel": {
      name: "PDF in Excel",
      action: "PDF in Excel umwandeln",
      title: "PDF in Excel umwandeln[[ – kostenlos]], Tabellen als XLSX | OnePDF",
      description:
        "Wandeln Sie PDF-Tabellen[[ kostenlos]] in eine Excel-Tabelle um. Wörter landen in Zeilen und Spalten, Zahlen bleiben Zahlen. Nichts wird hochgeladen.",
      h1: "PDF in Excel umwandeln",
      lead: "Holen Sie die Tabellen aus einem PDF in eine .xlsx-Arbeitsmappe: jede Seite ein Blatt, jede Zahl eine echte Zahl.",
      cta: "PDF auswählen",
      steps: [
        { title: "PDF auswählen", body: "Ein Kontoauszug, eine Rechnung, ein Bericht mit Tabellen: Wählen Sie es aus oder legen Sie es hier ab." },
        { title: "In Excel umwandeln", body: "Excel ist im Bereich Umwandeln ausgewählt. Klicken Sie auf Umwandeln." },
        { title: "Arbeitsmappe öffnen", body: "Jede Seite ist ein eigenes Blatt, mit den Wörtern in den Zeilen und Spalten, in denen sie standen." },
      ],
      about: [
        "Eine Tabelle in einem PDF ist nur eine Anordnung von Wörtern im Raster; die Datei weiß nicht, dass sie eine Tabelle bilden. OnePDF schaut, wo jedes Wort steht, macht aus den senkrechten Lücken Spalten und aus den Zeilen Zeilen und schreibt jede Seite in ein eigenes Blatt einer .xlsx-Arbeitsmappe.",
        "Beträge wie 1.234,50, (12) und 45 % werden zu echten Zahlen mit der Formatierung der Seite, Sie können sie also sofort summieren und sortieren, während Codes wie 007 Text bleiben. Kontoauszüge und Rechnungen bleiben die ganze Zeit auf Ihrem Gerät: Zum Umwandeln wird nichts hochgeladen.",
      ],
      features: [
        { title: "Zeilen und Spalten aus der Seite", body: "Wörter kommen nach ihrer Zeile in Zeilen und nach ihrer Position auf der Seite in Spalten, eine Tabelle liest sich also als Tabelle." },
        { title: "Zahlen, die sich summieren lassen", body: "1.234,50, (12) und 45 % werden zu den Zahlen, die sie sind, mit der Formatierung der Seite, Formeln funktionieren also sofort." },
        { title: "Fette Überschriften bleiben", body: "Fett gesetzter Text auf der Seite ist auch in seiner Zelle fett." },
      ],
      faq: [
        { q: "Findet es Tabellen automatisch?", a: "Ja. Es schaut, wo jedes Wort steht: Die senkrechten Lücken werden zu Spalten und die Zeilen zu Zeilen. Text außerhalb von Tabellen wird ebenfalls übernommen, eine Zeile pro Zeile." },
        { q: "Werden Zahlen zu echten Zahlen?", a: "Ja, wenn sie sich als Zahlen lesen. Ein Code mit führender Null wie 007 bleibt Text, damit er sich nicht ändert, und ein Betrag mit Währungszeichen bleibt, wie er ist." },
        { q: "Kann es einen gescannten Kontoauszug umwandeln?", a: "Führen Sie zuerst die OCR aus, damit die Wörter erkannt werden, und wandeln Sie dann in Excel um." },
        { q: "Wird mein PDF hochgeladen?", a: upload },
      ],
    },
    "pdf-to-powerpoint": {
      name: "PDF in PowerPoint",
      action: "PDF in PowerPoint umwandeln",
      title: "PDF in PowerPoint umwandeln[[ – kostenlos]], als PPTX | OnePDF",
      description:
        "Wandeln Sie PDF[[ kostenlos]] in PowerPoint um: jede Seite eine Folie mit bearbeitbaren Textfeldern, Bildern und Formen. Privat: nichts wird hochgeladen.",
      h1: "PDF in PowerPoint umwandeln",
      lead: "Machen Sie aus jeder PDF-Seite eine PowerPoint-Folie, deren Text, Bilder und Felder Sie weiter verschieben und bearbeiten können.",
      cta: "PDF auswählen",
      steps: [
        { title: "PDF auswählen", body: "Eine Präsentation, die als PDF kam, ein Handout, ein Plakat: Wählen Sie es aus oder legen Sie es ab." },
        { title: "In PowerPoint umwandeln", body: "PowerPoint ist im Bereich Umwandeln ausgewählt. Klicken Sie auf Umwandeln." },
        { title: "Folien bearbeiten", body: "Öffnen Sie die .pptx in PowerPoint, Keynote oder Google Präsentationen und ändern Sie, was Sie möchten." },
      ],
      about: [
        "Jemand schickt eine Präsentation als PDF, und Sie müssen eine Folie ändern. OnePDF baut jede Seite als PowerPoint-Folie neu auf: Jeder Absatz wird ein Textfeld in seiner Schrift, Größe und Farbe, Fotos und Logos werden als Originalbilder übernommen, gefüllte Rechtecke und gerade Linien werden zu Formen, die Sie umfärben können.",
        "Kurven und Freihandzeichnungen werden ausgelassen, und der Konverter sagt das, statt die ganze Folie zu einem Bild zu machen. Öffnen Sie die .pptx in PowerPoint, Keynote oder Google Präsentationen und bearbeiten Sie sie wie gewohnt.",
      ],
      features: [
        { title: "Textfelder, wo der Text war", body: "Jeder Absatz wird ein Textfeld an seiner Stelle auf der Folie, in seiner Schrift, Größe und Farbe." },
        { title: "Bilder bleiben Bilder", body: "Fotos und Logos werden als Originalbilder übernommen, nicht als Bildschirmfotos der Seite." },
        { title: "Felder und Linien als Formen", body: "Gefüllte Rechtecke und gerade Linien werden zu PowerPoint-Formen, die Sie umfärben und in der Größe ändern können." },
      ],
      faq: [
        { q: "Kann ich die Folien bearbeiten?", a: "Ja. Text steht in echten Textfeldern und Bilder sind echte Bilder, alles lässt sich also verschieben, umformatieren und neu schreiben." },
        { q: "Was passiert mit Seiten unterschiedlicher Größe?", a: "Eine Präsentation hat nur eine Foliengröße, Seiten anderer Größe werden also passend skaliert und zentriert. Der Konverter sagt, wenn er das tut." },
        { q: "Bleiben gekrümmte Zeichnungen erhalten?", a: "Rechtecke und gerade Linien ja. Kurven und Freihandzeichnungen werden ausgelassen, und der Konverter sagt Ihnen, wenn das passiert." },
        { q: "Wird mein PDF hochgeladen?", a: upload },
      ],
    },
    "pdf-to-jpg": {
      name: "PDF in JPG",
      action: "PDF in JPG umwandeln",
      title: "PDF in JPG umwandeln[[ – kostenlos]], Seiten als Bilder | OnePDF",
      description:
        "Wandeln Sie PDF-Seiten[[ kostenlos]] in JPG-Bilder um, ein Bild pro Seite mit 144 dpi. Läuft im Browser; Ihr PDF wird nirgendwohin hochgeladen.",
      h1: "PDF in JPG umwandeln",
      lead: "Speichern Sie die Seiten eines PDFs als JPG-Bilder: alle Seiten oder nur die eine, die Sie brauchen.",
      cta: "PDF auswählen",
      steps: [
        { title: "PDF auswählen", body: "Wählen Sie die Datei aus oder legen Sie sie auf dieser Seite ab." },
        { title: "Seiten auswählen", body: "Alle Seiten oder nur die angezeigte. JPG ist schon ausgewählt." },
        { title: "Bilder speichern", body: "Wählen Sie einen Ordner, und jede Seite wird als eigene .jpg gespeichert." },
      ],
      about: [
        "Jede Seite wird mit 144 Punkten pro Zoll gezeichnet, doppelt so groß wie bei 100 % auf dem Bildschirm, und als JPG gespeichert: Eine A4-Seite wird etwa 1190 × 1684 Pixel groß. Das ist scharf genug für Folien, Dokumente und Nachrichten und klein genug zum Verschicken.",
        "Speichern Sie alle Seiten in einen Ordner, der Reihe nach nummeriert, oder nur die Seite, die Sie gerade sehen. Für Text, Diagramme und Strichzeichnungen, die gestochen scharf bleiben müssen, wählen Sie im selben Bereich PNG.",
      ],
      features: [
        { title: "Scharf mit 144 dpi", body: "Doppelte Bildschirmauflösung: klar auf Handys und in Dokumenten, klein genug zum Verschicken." },
        { title: "Alle Seiten oder eine", body: "Speichern Sie ein ganzes Dokument in einen Ordner oder nur die angezeigte Seite." },
        { title: "Transparenz oder schärferer Text nötig?", body: "Wählen Sie im selben Bereich PNG: verlustfrei und am besten für Text und Diagramme." },
      ],
      faq: [
        { q: "Welche Auflösung haben die Bilder?", a: "144 Punkte pro Zoll, eine A4-Seite wird also etwa 1190 × 1684 Pixel groß." },
        { q: "JPG oder PNG?", a: "JPG ergibt kleinere Dateien und eignet sich für Fotos und Scans. PNG ist verlustfrei und hält Text und Strichzeichnungen gestochen scharf. Beides finden Sie im Bereich Umwandeln." },
        { q: "Wird mein PDF hochgeladen?", a: upload },
      ],
    },
    "pdf-to-png": {
      name: "PDF in PNG",
      action: "PDF in PNG umwandeln",
      title: "PDF in PNG umwandeln[[ – kostenlos]], verlustfreie Bilder | OnePDF",
      description:
        "Wandeln Sie PDF-Seiten[[ kostenlos]] in verlustfreie PNG-Bilder um. Text und Zeichnungen bleiben scharf. Läuft im Browser, Ihr PDF wird nie hochgeladen.",
      h1: "PDF in PNG umwandeln",
      lead: "Speichern Sie PDF-Seiten als verlustfreie PNG-Bilder: die richtige Wahl für Text, Diagramme und Schaubilder.",
      cta: "PDF auswählen",
      steps: [
        { title: "PDF auswählen", body: "Wählen Sie es aus oder legen Sie es irgendwo auf dieser Seite ab." },
        { title: "Seiten auswählen", body: "Alle Seiten oder die angezeigte. PNG ist schon ausgewählt." },
        { title: "Bilder speichern", body: "Jede Seite wird als eigene .png-Datei gespeichert." },
      ],
      about: [
        "PNG ist verlustfrei: Buchstaben, Linien und Farbflächen kommen genau so heraus, wie sie gezeichnet wurden, ohne die Unschärfe, die JPG-Kompression an Kanten erzeugt. Damit ist es das richtige Format für Seiten mit Text, Diagrammen, Schaubildern und Bildschirmfotos, die in eine Präsentation, ein Wiki oder ein Designwerkzeug sollen.",
        "Die Seiten werden mit 144 Punkten pro Zoll gezeichnet und als eine Datei pro Seite in dem Ordner gespeichert, den Sie wählen. OnePDF liest und zeichnet Ihr PDF in Ihrem Browser, es wird also nie hochgeladen.",
      ],
      features: [
        { title: "Verlustfrei", body: "Keine Kompressionsartefakte um Buchstaben oder Linien, egal wie nah Sie heranzoomen." },
        { title: "Für Folien und Dokumente", body: "Setzen Sie eine Seite direkt in eine Präsentation, ein Wiki oder ein Designwerkzeug." },
        { title: "Das ganze Dokument auf einmal", body: "Speichern Sie alle Seiten der Reihe nach nummeriert in einen Ordner Ihrer Wahl." },
      ],
      faq: [
        { q: "Warum PNG statt JPG?", a: "PNG hält Text, Diagramme und Strichzeichnungen gestochen scharf. JPG-Dateien sind kleiner und besser für Fotos." },
        { q: "Wie groß sind die Bilder?", a: "Die Seiten werden mit 144 Punkten pro Zoll gezeichnet, doppelt so groß wie bei 100 % auf dem Bildschirm." },
        { q: "Wird mein PDF hochgeladen?", a: upload },
      ],
    },
    "pdf-to-text": {
      name: "PDF in Text",
      action: "PDF in Text oder Markdown umwandeln",
      title: "PDF in Text umwandeln[[ – kostenlos]], Text oder Markdown | OnePDF",
      description:
        "Holen Sie den Text eines PDFs[[ kostenlos]] als reinen Text oder Markdown heraus, in Lesereihenfolge, mit Spalten. Scans nach der OCR. Ohne Upload.",
      h1: "PDF in Text oder Markdown umwandeln",
      lead: "Holen Sie die Wörter aus einem PDF in der Reihenfolge, in der man sie liest: als reinen Text oder als Markdown mit Überschriften und Listen.",
      cta: "PDF auswählen",
      steps: [
        { title: "PDF auswählen", body: "Wählen Sie es aus oder legen Sie es auf dieser Seite ab." },
        { title: "Text oder Markdown", body: "Reiner Text ist ausgewählt; wechseln Sie zu Markdown, um Überschriften, Fett, Listen und Tabellen zu behalten." },
        { title: "Datei speichern", body: "Eine .txt- oder .md-Datei wird auf Ihrem Gerät gespeichert." },
      ],
      about: [
        "Wer Text aus einem PDF kopiert, bekommt oft die Zeilen zweier Spalten durcheinander, weil ein PDF Text in der Reihenfolge speichert, in der er gezeichnet wurde, nicht in der, in der man ihn liest. OnePDF ermittelt zuerst die Lesereihenfolge: Spalten nacheinander, nebeneinanderstehende Blöcke zusammen.",
        "Speichern Sie ihn als reinen Text oder als Markdown, das Überschriften (erkannt an Text, der größer ist als der Fließtext), Fett, Kursiv, Listen und einfache Tabellen behält. So bringen Sie ein Dokument schnell in eine Notiz-App, ein Wiki oder einen Prompt.",
      ],
      features: [
        { title: "Lesereihenfolge, nicht Zeichenreihenfolge", body: "Spalten werden nacheinander gelesen und nebeneinanderstehende Blöcke bleiben zusammen, Absätze vermischen sich also nicht." },
        { title: "Markdown, das die Struktur behält", body: "Überschriften kommen aus Text, der größer ist als der Fließtext, und Fett, Kursiv, Listen und einfache Tabellen bleiben erhalten." },
        { title: "Auch gescannte Seiten", body: "Führen Sie zuerst die OCR aus, dann sind die erkannten Wörter dabei." },
      ],
      faq: [
        { q: "Funktioniert es mit gescannten PDFs?", a: "Ja, sobald der Scan per OCR erkannt wurde. Ohne OCR hat eine gescannte Seite keinen Text zum Herausholen, und der Konverter sagt, welche Seiten das sind." },
        { q: "Was behält das Markdown?", a: "Überschriften, Fett und Kursiv, Aufzählungen und nummerierte Listen sowie nebeneinanderstehenden Text als Tabellen. Schriften, Farben und Positionen gehören nicht zu Markdown." },
        { q: "Wird mein PDF hochgeladen?", a: upload },
      ],
    },
    "word-to-pdf": {
      name: "Word in PDF",
      action: "Word in PDF umwandeln",
      title: "Word in PDF umwandeln[[ – kostenlos]], DOCX zu PDF | OnePDF",
      description:
        "Wandeln Sie Word-Dokumente[[ kostenlos]] in PDF um: Überschriften, Listen, Tabellen, Bilder und Seitengrößen bleiben, in jeder Sprache. Ohne Upload.",
      h1: "Word in PDF umwandeln",
      lead: "Machen Sie aus einer .docx ein PDF, das auf jedem Gerät gleich aussieht, mit Formatvorlagen, Listen, Tabellen und Bildern.",
      cta: "Word-Datei auswählen",
      steps: [
        { title: ".docx auswählen", body: "Wählen Sie das Word-Dokument aus oder legen Sie es hier ab." },
        { title: "Es wird ein PDF", body: "Das Dokument wird Seite für Seite gesetzt und öffnet sich als PDF, das Sie prüfen können." },
        { title: "Speichern", body: "Klicken Sie auf Speichern, um das PDF zu behalten, oder bearbeiten Sie es zuerst mit einem beliebigen Werkzeug." },
      ],
      about: [
        "OnePDF setzt eine .docx Seite für Seite in Ihrem Browser und folgt dabei den Formatvorlagen des Dokuments: Überschriften, Schriften, Größen, Farben, Aufzählungszeichen und Nummerierung, Tabellen mit verbundenen Zellen und Schattierung, Bilder an ihrer Stelle. Text jeder Schrift wird richtig gesetzt, auch Arabisch, Hebräisch, Hindi und Chinesisch.",
        "Fehlt eine Schrift des Dokuments auf Ihrem Gerät, wird die ähnlichste der gleichen Art verwendet, und Sie erfahren, welche. Kopf- und Fußzeilen werden noch nicht übernommen; der Konverter sagt, wenn ein Dokument welche hat. Das PDF öffnet sich im Editor, Sie können es also prüfen, unterschreiben oder mit anderen Dateien zusammenfügen, bevor Sie speichern.",
      ],
      features: [
        { title: "Formatvorlagen und Listen", body: "Überschriften, Schriften, Größen, Farben, Aufzählungen und nummerierte Listen folgen den Formatvorlagen des Dokuments." },
        { title: "Tabellen und Bilder", body: "Tabellen behalten Spalten, verbundene Zellen und Schattierung; JPEG- und PNG-Bilder bleiben an ihrer Stelle." },
        { title: "Jede Schrift", body: "Arabisch, Hebräisch, Hindi, Chinesisch, Yoruba: Text in jeder Sprache wird richtig gesetzt und gezeichnet." },
      ],
      faq: [
        { q: "Welche Word-Dateien kann ich umwandeln?", a: "Jede .docx, das Format, das Word seit 2007 speichert. Eine ältere .doc öffnen Sie in Word, speichern sie als .docx und wandeln sie dann um." },
        { q: "Bleiben meine Schriften erhalten?", a: "Die Schriften Ihres Dokuments werden verwendet, wenn dieses Gerät sie hat. Sonst wird die ähnlichste der gleichen Art (mit Serifen, ohne Serifen oder Festbreite) verwendet, und der Konverter sagt, welche Schriften ersetzt wurden." },
        { q: "Werden Kopf- und Fußzeilen übernommen?", a: "Noch nicht. Fließtext, Tabellen, Listen und Bilder ja; der Konverter sagt, wenn ein Dokument Kopf- oder Fußzeilen hat, die er ausgelassen hat." },
        { q: "Wird mein Dokument hochgeladen?", a: upload },
      ],
    },
    "excel-to-pdf": {
      name: "Excel in PDF",
      action: "Excel in PDF umwandeln",
      title: "Excel in PDF umwandeln[[ – kostenlos]], XLSX zu PDF | OnePDF",
      description:
        "Wandeln Sie Excel-Tabellen[[ kostenlos]] in PDF um: .xlsx, .xls und .ods. Jedes Blatt als sauberes Raster, das auf die Seite passt. Nichts wird hochgeladen.",
      h1: "Excel in PDF umwandeln",
      lead: "Drucken Sie eine Arbeitsmappe als PDF: jedes Blatt als ordentliches Raster, quer gedreht oder angepasst, wenn es breit ist.",
      cta: "Tabelle auswählen",
      steps: [
        { title: "Tabelle auswählen", body: "Eine .xlsx-, .xlsm-, .xls- oder OpenDocument-.ods-Datei." },
        { title: "Sie wird ein PDF", body: "Jedes Blatt wird nacheinander gedruckt, mit seinem Namen oben, wenn es mehrere gibt." },
        { title: "Speichern", body: "Klicken Sie auf Speichern, um das PDF zu behalten." },
      ],
      about: [
        "Eine Tabelle passt selten von allein auf eine Seite. OnePDF druckt jedes Blatt als sauberes Raster, dreht breite Blätter ins Querformat oder passt sie an und setzt sehr breite auf der nächsten Seite fort. Zahlen stehen rechtsbündig, Text linksbündig, und langer Text läuft in leere Nachbarzellen über, wie Excel es zeigt.",
        "Es liest .xlsx, .xlsm und .xlsb, das ältere .xls und OpenDocument-.ods aus LibreOffice. Werte werden wie im Excel-Format Standard angezeigt, Datumsangaben als Jahr-Monat-Tag; Zellfarben, Rahmen und Diagramme werden noch nicht übernommen, und der Konverter sagt das.",
      ],
      features: [
        { title: "Passt auf die Seite", body: "Breite Blätter werden quer gedreht oder verkleinert; sehr breite setzen ihre Spalten auf der nächsten Seite fort." },
        { title: "Liest sich wie Excel", body: "Zahlen rechts, Text links, langer Text läuft in leere Nachbarzellen über, wie Excel es zeigt." },
        { title: "Alte und offene Formate", body: "Excel-97–2003-.xls und LibreOffice-.ods werden genauso umgewandelt wie .xlsx." },
      ],
      faq: [
        { q: "Welche Tabellenformate funktionieren?", a: ".xlsx, .xlsm, .xlsb, das ältere .xls und OpenDocument-.ods." },
        { q: "Bleiben Zellfarben und Zahlenformate erhalten?", a: "Werte werden wie im Excel-Format Standard angezeigt, Datumsangaben als Jahr-Monat-Tag. Zellfarben, Rahmen, Schriften und Diagramme werden noch nicht übernommen, und der Konverter sagt das." },
        { q: "Wird meine Tabelle hochgeladen?", a: upload },
      ],
    },
    "powerpoint-to-pdf": {
      name: "PowerPoint in PDF",
      action: "PowerPoint in PDF umwandeln",
      title: "PowerPoint in PDF umwandeln[[ – kostenlos]], PPTX zu PDF | OnePDF",
      description:
        "Wandeln Sie PowerPoint-Präsentationen[[ kostenlos]] in PDF um: eine Seite pro Folie mit Design, Layout, Text und Bildern. Privat, ohne Upload.",
      h1: "PowerPoint in PDF umwandeln",
      lead: "Teilen Sie eine Präsentation als PDF, das jeder öffnen kann: eine Seite pro Folie, mit Designfarben, Schriften, Aufzählungen und Bildern.",
      cta: "Präsentation auswählen",
      steps: [
        { title: ".pptx auswählen", body: "Wählen Sie die Präsentation aus oder legen Sie sie auf dieser Seite ab." },
        { title: "Sie wird ein PDF", body: "Jede sichtbare Folie wird eine Seite in der Größe der Folie." },
        { title: "Speichern", body: "Klicken Sie auf Speichern, um das PDF zu behalten, oder fügen Sie es vorher mit anderen Dateien zusammen." },
      ],
      about: [
        "Ein PDF öffnet sich auf jedem Gerät gleich, deshalb ist es der sichere Weg, Folien zu verschicken. OnePDF zeichnet jede sichtbare Folie als Seite in Foliengröße, mit Designfarben, Schriften, Platzhaltern, Aufzählungen, Hintergründen und Bildern aus der Folie, ihrem Layout und ihrem Master, so wie PowerPoint sie zeichnet.",
        "Rechtecke, abgerundete Felder, Ellipsen, Pfeile, Linien und Tabellen behalten Füllungen und Konturen. Ausgeblendete Folien werden übersprungen, wie beim Drucken in PowerPoint. Diagramme und SmartArt werden noch nicht gezeichnet, und der Konverter sagt, wie viele ausgelassen wurden.",
      ],
      features: [
        { title: "Designs und Layouts", body: "Platzhalter, Textformate, Aufzählungen, Hintergrundfarben und Bilder kommen aus der Folie, ihrem Layout und ihrem Master, so wie PowerPoint sie zeichnet." },
        { title: "Formen und Tabellen", body: "Rechtecke, abgerundete Felder, Ellipsen, Pfeile, Linien und Tabellen werden mit Füllungen und Konturen gezeichnet." },
        { title: "Ausgeblendete Folien übersprungen", body: "Folien, die Sie ausgeblendet haben, bleiben weg, wie PowerPoint es beim Drucken tut." },
      ],
      faq: [
        { q: "Werden Animationen oder Notizen übernommen?", a: "Nein. Ein PDF hat keine Animationen, und Sprechernotizen werden nicht auf die Folien gedruckt." },
        { q: "Werden Diagramme umgewandelt?", a: "Noch nicht. Diagramme und SmartArt-Grafiken werden ausgelassen, und der Konverter sagt, wie viele." },
        { q: "Wird meine Präsentation hochgeladen?", a: upload },
      ],
    },
    "jpg-to-pdf": {
      name: "JPG in PDF",
      action: "JPG in PDF umwandeln",
      title: "JPG in PDF umwandeln[[ – kostenlos]], Fotos als ein PDF | OnePDF",
      description:
        "Wandeln Sie JPG-Fotos[[ kostenlos]] in ein PDF um. Mehrere Bilder werden ein PDF, eins pro Seite, richtig herum. Nichts verlässt Ihr Gerät.",
      h1: "JPG in PDF umwandeln",
      lead: "Fassen Sie Fotos, Scans und Bildschirmfotos in einem PDF zusammen: eine Seite pro Bild, jedes richtig herum.",
      cta: "Bilder auswählen",
      steps: [
        { title: "Bilder auswählen", body: "Wählen Sie eine oder mehrere JPG- oder PNG-Dateien aus oder legen Sie sie hier ab." },
        { title: "Sie werden ein PDF", body: "Jedes Bild ist eine Seite in seiner Größe, so gedreht, wie die Kamera gehalten wurde." },
        { title: "Speichern", body: "Klicken Sie auf Speichern, oder bearbeiten, ordnen oder komprimieren Sie es vorher." },
      ],
      about: [
        "Sie fotografieren eine Quittung, ein unterschriebenes Formular oder ein Whiteboard und haben ein JPG, obwohl ein PDF verlangt war. Wählen Sie ein Bild oder mehrere, und jedes wird eine Seite desselben PDFs, in seiner Größe und so gedreht, wie die Kamera gehalten wurde, nicht wie der Sensor es gespeichert hat.",
        "Vor dem Speichern können Sie die Seiten umordnen, Text hinzufügen, die Datei für E-Mails komprimieren oder die OCR ausführen, damit die Wörter in den Fotos durchsuchbar und kopierbar werden. Ihre Fotos werden von Ihrem Browser gelesen und nie hochgeladen.",
      ],
      features: [
        { title: "Richtig herum", body: "Seitlich aufgenommene Handyfotos werden so gedreht, wie sie aufgenommen wurden, nicht wie der Sensor sie gespeichert hat." },
        { title: "Viele Bilder, ein PDF", body: "Wählen Sie so viele, wie Sie möchten; jedes wird eine eigene Seite, in der gewählten Reihenfolge." },
        { title: "Vor dem Speichern bearbeiten", body: "Text hinzufügen, Seiten umordnen, ein fotografiertes Dokument per OCR erkennen oder für E-Mails komprimieren." },
      ],
      faq: [
        { q: "Kann ich mehrere Bilder in einem PDF zusammenfassen?", a: "Ja. Wählen Sie alle auf einmal aus, und jedes wird eine Seite desselben PDFs." },
        { q: "Kann ich die Wörter in einem Foto durchsuchbar machen?", a: "Ja. Führen Sie nach dem Umwandeln über die Werkzeugliste die OCR aus, um den Text zu erkennen." },
        { q: "Werden meine Fotos hochgeladen?", a: upload },
      ],
    },
    "png-to-pdf": {
      name: "PNG in PDF",
      action: "PNG in PDF umwandeln",
      title: "PNG in PDF umwandeln[[ – kostenlos]], Bilder als PDF | OnePDF",
      description:
        "Wandeln Sie PNG-Bilder[[ kostenlos]] in PDF um, samt Transparenz. Fassen Sie mehrere in einem Dokument zusammen. Läuft im Browser, ohne Upload.",
      h1: "PNG in PDF umwandeln",
      lead: "Machen Sie ein PDF aus Bildschirmfotos, Diagrammen und anderen PNG-Bildern: eine Seite pro Bild, Pixel für Pixel.",
      cta: "Bilder auswählen",
      steps: [
        { title: "Bilder auswählen", body: "Wählen Sie eine oder mehrere PNG- (oder JPG-)Dateien aus." },
        { title: "Sie werden ein PDF", body: "Jedes Bild ist eine Seite in seiner eigenen Größe." },
        { title: "Speichern", body: "Klicken Sie auf Speichern, um das PDF zu behalten." },
      ],
      about: [
        "PNG-Bilder kommen Pixel für Pixel ins PDF: Nichts wird neu komprimiert, Bildschirmfotos und Diagramme bleiben also genauso scharf, und transparente Bereiche bleiben auf der Seite transparent.",
        "Wählen Sie mehrere Bilder, PNG und JPG zusammen, und jedes wird eine Seite in seiner eigenen Größe in einem Dokument. Ist das Ergebnis größer als nötig, kann PDF komprimieren es danach verkleinern.",
      ],
      features: [
        { title: "Verlustfrei", body: "PNG-Pixel werden unverändert eingebettet, ohne neue Kompression." },
        { title: "Transparenz bleibt", body: "Durchsichtige Bereiche bleiben auf der Seite durchsichtig." },
        { title: "Vom Bildschirmfoto zum Dokument", body: "Machen Sie aus einer Reihe von Bildschirmfotos ein PDF zum Verschicken oder Drucken." },
      ],
      faq: [
        { q: "Wird die Bildqualität verringert?", a: "Nein. PNG-Bilder werden ohne neue Kompression eingebettet. Nutzen Sie danach Komprimieren, wenn Sie eine kleinere Datei möchten." },
        { q: "Kann ich PNG und JPG mischen?", a: "Ja. Wählen Sie beide Arten zusammen aus, und jedes Bild wird eine Seite." },
        { q: "Werden meine Bilder hochgeladen?", a: upload },
      ],
    },
    "text-to-pdf": {
      name: "Text in PDF",
      action: "Text oder Markdown in PDF umwandeln",
      title: "Text in PDF umwandeln[[ – kostenlos]], TXT und Markdown | OnePDF",
      description:
        "Wandeln Sie eine .txt- oder Markdown-Datei[[ kostenlos]] in PDF um. Markdown-Überschriften, Fett, Kursiv und Listen werden richtig gesetzt. Ohne Upload.",
      h1: "Text oder Markdown in PDF umwandeln",
      lead: "Machen Sie aus einer reinen Text- oder Markdown-Datei ein sauberes, umbrochenes PDF.",
      cta: "Textdatei auswählen",
      steps: [
        { title: "Datei auswählen", body: "Eine .txt-, .md- oder .markdown-Datei." },
        { title: "Sie wird ein PDF", body: "Markdown-Überschriften, Hervorhebungen und Listen werden gesetzt; reiner Text behält seine Zeilen." },
        { title: "Speichern", body: "Klicken Sie auf Speichern, um das PDF zu behalten." },
      ],
      about: [
        "Eine .txt-Datei behält ihre Zeilen, wie sie sind, auf sauberen Seiten mit gleichmäßigen Rändern, die dort umbrechen, wo sie sollen. Eine Markdown-Datei wird gesetzt: Überschriften werden Überschriften, Hervorhebungen werden Fett und Kursiv, Listen werden Listen, statt die getippten Zeichen zu zeigen.",
        "Jeder Absatz des PDFs ist echter Text, er lässt sich also durchsuchen und kopieren und später mit PDF bearbeiten neu schreiben oder umformatieren.",
      ],
      features: [
        { title: "Markdown-Formatierung", body: "Überschriften, Fett, Kursiv und Listen werden gesetzt, nicht als Zeichen angezeigt." },
        { title: "Fließende Seiten", body: "Lange Dateien werden mit gleichmäßigen Rändern auf Seiten umbrochen." },
        { title: "Danach bearbeitbar", body: "Jeder Absatz des PDFs lässt sich danach mit PDF bearbeiten neu schreiben oder umformatieren." },
      ],
      faq: [
        { q: "Wird Markdown unterstützt?", a: "Ja. Überschriften, Fett, Kursiv und Listen in .md- und .markdown-Dateien werden gesetzt." },
        { q: "Wird meine Datei hochgeladen?", a: upload },
      ],
    },
    "create-pdf": {
      name: "PDF erstellen",
      action: "ein PDF neu erstellen",
      title: "PDF online erstellen[[ – kostenlos]], neues PDF schreiben | OnePDF",
      description:
        "Schreiben Sie[[ kostenlos]] ein neues PDF im Browser: Überschriften, Listen, Tabellen, Links und Bilder auf A4- oder Letter-Seiten. Oder mit leeren Seiten.",
      h1: "Ein PDF neu erstellen",
      lead: "Schreiben Sie ein Dokument und machen Sie es zum PDF, oder beginnen Sie mit leeren Seiten und setzen Sie darauf, was Sie möchten.",
      cta: "Mit dem Schreiben beginnen",
      steps: [
        { title: "Schreiben", body: "Tippen Sie Ihr Dokument: Überschriften, Fett und Farben, Listen, Tabellen, Links und Bilder, im Papierformat Ihrer Wahl." },
        { title: "PDF erstellen", body: "Klicken Sie auf PDF erstellen. Die Seiten werden gesetzt und das PDF öffnet sich im Editor, wo alle anderen Werkzeuge funktionieren." },
        { title: "Speichern", body: "Speichern Sie das PDF, oder laden Sie Ihren Text als Word-Dokument herunter, um ihn später weiterzubearbeiten." },
      ],
      about: [
        "Nicht jedes PDF beginnt als andere Datei. Schreiben Sie eines hier wie in einer Textverarbeitung: Überschriften, Fett und Farben, Listen, Tabellen, Links und Bilder, auf A4-, Letter-, Legal- oder A5-Papier, hoch oder quer, mit den Rändern Ihrer Wahl. Klicken Sie auf PDF erstellen, und die Seiten werden in Ihrem Browser gesetzt.",
        "Das PDF öffnet sich im Editor, wo alle anderen Werkzeuge funktionieren, und was Sie geschrieben haben, lässt sich auch als Word-Dokument herunterladen, um später weiterzumachen. Oder beginnen Sie mit leeren Seiten und setzen Sie Text, Bilder, Formen und Unterschriften, wohin Sie möchten. Ihr Entwurf wird beim Schreiben in diesem Browser gespeichert, ein Neuladen verliert ihn also nicht.",
      ],
      features: [
        { title: "Ein echtes Dokument, kein Bild", body: "Der Text im PDF ist echter Text: Er lässt sich durchsuchen, kopieren und wieder bearbeiten." },
        { title: "Papier und Ränder", body: "A4, Letter, Legal oder A5, hoch oder quer, mit den Rändern, die Sie möchten." },
        { title: "Auch leere Seiten", body: "Beginnen Sie mit so vielen leeren Seiten wie nötig und fügen Sie mit den Werkzeugen des Editors Text, Bilder, Formen und Unterschriften hinzu." },
        { title: "Auch als Word", body: "Was Sie schreiben, lässt sich als .docx herunterladen, um es in Word, Google Docs oder LibreOffice zu öffnen." },
      ],
      faq: [
        { q: "Kann ich ein PDF ohne Word erstellen?", a: "Ja. Schreiben Sie es hier und klicken Sie auf PDF erstellen: OnePDF setzt die Seiten in Ihrem Browser. Mehr braucht es nicht." },
        { q: "Kann ich Bilder und Tabellen hinzufügen?", a: "Ja. Fügen Sie ein Bild von Ihrem Gerät ein oder eine Tabelle mit so vielen Zeilen und Spalten, wie Sie brauchen. Beides bleibt im PDF erhalten." },
        { q: "Kann ich mit einem leeren PDF beginnen?", a: "Ja. Wählen Sie Leere Seiten, wie viele und in welcher Größe, und das leere PDF öffnet sich im Editor, wo Sie Text, Bilder, Formen oder eine Unterschrift hinzufügen." },
        { q: "Wird hochgeladen, was ich schreibe?", a: upload },
      ],
    },
    "edit-pdf": {
      name: "PDF bearbeiten",
      action: "den Text eines PDFs bearbeiten",
      title: "PDF online bearbeiten[[ – kostenlos]], Text in PDFs ändern | OnePDF",
      description:
        "Bearbeiten Sie[[ kostenlos]] den Text jedes PDFs im Browser. Neu schreiben in den Schriften des Dokuments, Absätze verschieben, Text und Bilder einfügen.",
      h1: "PDF-Text online bearbeiten",
      lead: "Klicken Sie auf einen Absatz und schreiben Sie ihn neu.",
      cta: "PDF zum Bearbeiten auswählen",
      steps: [
        { title: "PDF öffnen", body: "Wählen Sie es aus oder legen Sie es irgendwo auf dieser Seite ab." },
        { title: "Klicken und tippen", body: "Klicken Sie auf einen Absatz, um ihn neu zu schreiben; ziehen Sie ihn, um ihn zu verschieben. Schrift, Größe, Farbe und Ausrichtung ändern Sie in der Seitenleiste." },
        { title: "Speichern", body: "Speichern schreibt Ihre Änderungen in die Datei auf Ihrem Gerät." },
      ],
      about: [
        "Viele PDF-Editoren lassen Sie nur Text über eine Seite legen oder die alten Wörter mit einem weißen Kästchen abdecken und darüber tippen. OnePDF ändert die Wörter selbst: Klicken Sie auf einen Absatz und schreiben Sie ihn in der Schrift neu, die das Dokument schon verwendet, mit Strichstärke, Neigung, Abstand und Unterstreichung, damit die Änderung nicht auffällt. Ziehen Sie einen Absatz, um ihn zu verschieben.",
        "Schrift, Größe, Farbe, Fett, Kursiv, Ausrichtung, Zeilen- und Zeichenabstand lassen sich für jede Textstelle ändern, und Zeichen, die der Schrift des Dokuments fehlen, etwa ein Währungszeichen oder eine andere Schrift, werden mit einer Schrift gezeichnet, die sie hat, und für Sie eingebettet. Gescannte Seiten werden nach der OCR bearbeitbar. Das PDF wird auf Ihrem Gerät bearbeitet.",
      ],
      features: [
        { title: "In den Schriften des Dokuments", body: "Neu geschriebener Text erscheint in der Schrift, die das PDF schon verwendet, mit Strichstärke, Neigung, Abstand und Unterstreichung, damit die Änderung nicht auffällt." },
        { title: "Alles, was eine Textverarbeitung kann", body: "Schrift, Größe, Fett, Kursiv, Unterstreichung, Farbe, Ausrichtung, Zeilen- und Zeichenabstand sowie Groß-/Kleinschreibung für jede Textstelle." },
        { title: "Jede Sprache", body: "Tippen Sie das Naira-Zeichen, Yoruba-Akzente, Arabisch oder Hindi: Eine Schrift mit diesen Zeichen wird gefunden und für Sie eingebettet." },
        { title: "Gescannte Dokumente bearbeiten", body: "Führen Sie bei einem Scan die OCR aus, und seine Wörter werden auf der Seite zu bearbeitbarem Text." },
      ],
      faq: [
        { q: "Kann ich den vorhandenen Text eines PDFs bearbeiten, nicht nur neuen hinzufügen?", a: "Ja. Klicken Sie auf einen Absatz, um ihn an Ort und Stelle neu zu schreiben, und ziehen Sie ihn, um ihn zu verschieben." },
        { q: "Passen meine Änderungen zum Rest des Dokuments?", a: "Ja. Neue Wörter erscheinen in der eingebetteten Schrift des Dokuments, mit ihrer Größe, Strichstärke, Farbe und ihrem Abstand." },
        { q: "Kann ich ein gescanntes PDF bearbeiten?", a: "Ja. Führen Sie über die Werkzeugliste die OCR aus; die erkannten Wörter lassen sich dann wie jeder andere Text bearbeiten." },
        { q: "Wird mein PDF hochgeladen?", a: upload },
        { q: "Brauche ich ein Konto?", a: "Nein. Öffnen Sie eine Datei und legen Sie los: Kein Werkzeug braucht ein Konto. Melden Sie sich mit einem TensorActivity-Konto an, wenn Ihre Dateien für Sie aufbewahrt werden sollen, auf jedem Gerät, auf dem Sie sich anmelden." },
      ],
    },
    "add-text-to-pdf": {
      name: "Text zu PDF hinzufügen",
      action: "Text zu einem PDF hinzufügen",
      title: "Text zu PDF hinzufügen[[ – kostenlos]], überall schreiben | OnePDF",
      description:
        "Schreiben Sie[[ kostenlos]] auf ein PDF: Text an beliebiger Stelle einfügen, in Schrift, Größe und Farbe Ihrer Wahl, dann speichern. Ohne Upload.",
      h1: "Text zu einem PDF hinzufügen",
      lead: "Tippen Sie neue Wörter an jede Stelle einer Seite: eine Lücke füllen, eine Zeichnung beschriften, eine Notiz zu einem Formular.",
      cta: "PDF auswählen",
      steps: [
        { title: "PDF öffnen", body: "Wählen Sie es aus oder legen Sie es auf dieser Seite ab." },
        { title: "Wörter tippen", body: "Tippen Sie sie in der Seitenleiste und ziehen Sie dann ein Feld auf der Seite, wo sie stehen sollen." },
        { title: "Speichern", body: "Speichern schreibt den Text ins PDF." },
      ],
      about: [
        "Manchmal müssen Sie auf ein PDF schreiben, statt es zu ändern: eine Lücke in einem Formular ohne Felder füllen, eine Zeichnung beschriften, ein Datum oder eine Notiz hinzufügen. Tippen Sie Ihre Wörter in der Seitenleiste, ziehen Sie ein Feld auf der Seite, wo sie stehen sollen, und wählen Sie Schrift, Größe und Farbe.",
        "Die Wörter werden als echter Text hinzugefügt, sie lassen sich also durchsuchen und kopieren, und Sie können sie später anklicken, um sie neu zu schreiben, umzuformatieren oder zu verschieben. Das funktioniert auch auf gescannten Seiten, wo der Text über dem Scan liegt.",
      ],
      features: [
        { title: "Echter Text, kein Bild", body: "Hinzugefügte Wörter lassen sich später durchsuchen, kopieren und bearbeiten." },
        { title: "Ihr Stil", body: "Wählen Sie Schrift, Größe und Farbe und ändern Sie sie jederzeit." },
        { title: "Jedes Zeichen", body: "Währungszeichen, Akzente und andere Schriften werden mit einer Schrift gezeichnet, die sie hat." },
      ],
      faq: [
        { q: "Kann ich den Text nach dem Hinzufügen ändern?", a: "Ja. Klicken Sie darauf, um ihn neu zu schreiben oder umzuformatieren, oder ziehen Sie ihn an eine andere Stelle." },
        { q: "Kann ich auf einem gescannten Dokument schreiben?", a: "Ja. Hinzugefügter Text liegt über dem Scan wie auf jeder anderen Seite." },
        { q: "Wird mein PDF hochgeladen?", a: upload },
      ],
    },
    "annotate-pdf": {
      name: "PDF kommentieren",
      action: "ein PDF markieren und kommentieren",
      title: "PDF kommentieren[[ – kostenlos]], markieren und zeichnen | OnePDF",
      description:
        "Markieren, unterstreichen und kommentieren Sie ein PDF[[ kostenlos]]. Notizen, Formen, Pfeile, Stempel und Zeichnungen, die jeder PDF-Reader zeigt.",
      h1: "Ein PDF markieren und kommentieren",
      lead: "Bearbeiten Sie ein PDF wie auf Papier: Markierungen, Notizen, Pfeile und Stempel, als Standardanmerkungen, die jeder Reader zeigt.",
      cta: "PDF auswählen",
      steps: [
        { title: "PDF öffnen", body: "Wählen Sie es aus oder legen Sie es hier ab." },
        { title: "Markieren", body: "Ziehen Sie über Wörter, um sie hervorzuheben, oder wählen Sie Notiz, Form, Pfeil oder Stift." },
        { title: "Speichern", body: "Ihre Markierungen werden als Standardanmerkungen gespeichert." },
      ],
      about: [
        "Hervorhebungen, Unterstreichungen, Durchstreichungen, Notizen, Textfelder, Formen, Pfeile, Freihandstriche und Stempel wie GENEHMIGT, BEZAHLT und ENTWURF werden als Standard-PDF-Anmerkungen gespeichert. Sie erscheinen in Adobe Reader, Browsern, Vorschau und jedem anderen PDF-Reader, getrennt vom eigentlichen Seiteninhalt.",
        "Die Seite Alle Kommentare listet jeden Kommentar und jede Markierung der Datei auf, ein geprüftes Dokument lässt sich also Notiz für Notiz durcharbeiten.",
      ],
      features: [
        { title: "Textmarkierungen", body: "Wörter hervorheben, unterstreichen, durchstreichen oder wellig unterstreichen, in jeder Farbe." },
        { title: "Notizen und Textfelder", body: "Heften Sie einen Kommentar an eine Stelle oder schreiben Sie in ein Feld auf der Seite." },
        { title: "Formen, Pfeile und Freihand", body: "Rechtecke, Kreise, Linien, Pfeile, Vielecke und Freihandzeichnen." },
        { title: "Stempel", body: "GENEHMIGT, BEZAHLT, ENTWURF und mehr, in der Größe des Felds, das Sie ziehen." },
      ],
      faq: [
        { q: "Sehen andere meine Markierungen und Kommentare?", a: "Ja. Es sind Standard-PDF-Anmerkungen, die Adobe Reader, Browser, Vorschau und jeder andere Reader anzeigen." },
        { q: "Kann ich alle Kommentare an einer Stelle sehen?", a: "Ja. Die Seite Alle Kommentare listet jeden Kommentar und jede Markierung der Datei auf." },
        { q: "Wird mein PDF hochgeladen?", a: upload },
      ],
    },
    "add-image-to-pdf": {
      name: "Bild in PDF einfügen",
      action: "ein Bild in ein PDF einfügen",
      title: "Bild in PDF einfügen[[ – kostenlos]], JPG oder PNG | OnePDF",
      description:
        "Fügen Sie[[ kostenlos]] ein Bild in ein PDF ein: ein Logo, ein Foto oder eine gescannte Unterschrift, platziert und skaliert, wo Sie es aufziehen. Ohne Upload.",
      h1: "Ein Bild in ein PDF einfügen",
      lead: "Setzen Sie ein Logo, ein Foto oder eine gescannte Unterschrift auf jede Seite, in der Größe und an der Stelle Ihrer Wahl.",
      cta: "PDF auswählen",
      steps: [
        { title: "PDF öffnen", body: "Wählen Sie es aus oder legen Sie es auf dieser Seite ab." },
        { title: "Bild platzieren", body: "Wählen Sie in der Seitenleiste ein JPG oder PNG und ziehen Sie ein Feld auf der Seite." },
        { title: "Speichern", body: "Das Bild wird im PDF gespeichert." },
      ],
      about: [
        "Setzen Sie ein Logo auf einen Briefbogen, ein Foto in einen Bericht oder eine gescannte Unterschrift auf einen Vertrag. Wählen Sie ein JPG oder PNG, ziehen Sie ein Feld auf der Seite, und das Bild passt sich ein, ohne verzerrt zu werden; ein transparentes PNG sitzt ohne weißes Quadrat auf der Seite.",
        "Hinzugefügte Bilder lassen sich danach weiter verschieben, skalieren und löschen. Für dasselbe Bild auf jeder Seite, dezent und schräg, nutzen Sie stattdessen Wasserzeichen.",
      ],
      features: [
        { title: "Behält seine Proportionen", body: "Das Bild passt sich in das gezogene Feld ein, ohne gestreckt zu werden." },
        { title: "Transparente PNGs", body: "Logos und Unterschriften mit durchsichtigem Hintergrund sitzen sauber auf der Seite." },
        { title: "Später verschieben und skalieren", body: "Hinzugefügte Bilder lassen sich später verschieben, skalieren und löschen." },
      ],
      faq: [
        { q: "Welche Bildformate kann ich einfügen?", a: "JPG und PNG, auch PNGs mit Transparenz." },
        { q: "Wird mein PDF hochgeladen?", a: upload },
      ],
    },
    "fill-pdf-form": {
      name: "PDF-Formular ausfüllen",
      action: "ein PDF-Formular ausfüllen",
      title: "PDF-Formular online ausfüllen[[ – kostenlos]] | OnePDF",
      description:
        "Füllen Sie PDF-Formulare[[ kostenlos]] aus: in Textfelder tippen, Kästchen ankreuzen, Optionen wählen, dann speichern oder reduzieren. Nichts wird hochgeladen.",
      h1: "Ein PDF-Formular ausfüllen",
      lead: "Tippen Sie in die Felder eines Formulars, kreuzen Sie seine Kästchen an und wählen Sie seine Optionen.",
      cta: "Formular auswählen",
      steps: [
        { title: "Formular öffnen", body: "Wählen Sie das PDF-Formular aus oder legen Sie es hier ab." },
        { title: "Felder ausfüllen", body: "Jedes Feld steht in der Seitenleiste: tippen, ankreuzen oder auswählen." },
        { title: "Speichern oder reduzieren", body: "Speichern Sie das ausgefüllte Formular oder reduzieren Sie es zum Verschicken auf die Seite." },
      ],
      about: [
        "Viele PDF-Formulare haben eingebaute Felder: Textfelder, Kontrollkästchen, Optionsfelder und Auswahllisten. OnePDF listet jedes Feld in der Seitenleiste auf, ein langes Formular lässt sich also von oben nach unten ausfüllen, ohne das nächste Feld zu suchen, und speichert die Antworten in den Feldern des Formulars.",
        "Wenn Sie fertig sind, reduzieren Sie das Formular, damit die Antworten Teil der Seite werden und niemand sie ändern kann. Ein Formular, das nur eine gedruckte Seite mit Linien ist, füllen Sie mit Text hinzufügen aus und unterschreiben es mit PDF unterschreiben.",
      ],
      features: [
        { title: "Die Felder des Formulars", body: "Textfelder, Kontrollkästchen, Optionsfelder und Auswahllisten werden so ausgefüllt, wie das Formular sie definiert." },
        { title: "Keine Felder? Trotzdem tippen", body: "Für ein Formular, das nur eine gedruckte Seite ist, nutzen Sie Text hinzufügen, um auf die Linien zu schreiben." },
        { title: "Am Ende reduzieren", body: "Machen Sie die Antworten zum Teil der Seite, damit niemand sie ändern kann." },
      ],
      faq: [
        { q: "Was, wenn mein PDF-Formular keine ausfüllbaren Felder hat?", a: "Nutzen Sie Text hinzufügen, um an jeder Stelle der Seite zu tippen, und Unterschreiben, um Ihre Unterschrift hinzuzufügen." },
        { q: "Kann ich das Formular auch unterschreiben?", a: "Ja. Zeichnen Sie Ihre Unterschrift, setzen Sie ein Bild Ihrer Unterschrift ein oder signieren Sie auf der Seite Unterschreiben mit einem Zertifikat." },
        { q: "Wird mein Formular hochgeladen?", a: upload },
      ],
    },
    "sign-pdf": {
      name: "PDF unterschreiben",
      action: "ein PDF unterschreiben",
      title: "PDF unterschreiben[[ – kostenlos]], von Hand oder digital | OnePDF",
      description:
        "Unterschreiben Sie ein PDF[[ kostenlos]]: Unterschrift zeichnen, als Bild einfügen oder mit einem digitalen Zertifikat signieren. Privat, ohne Upload.",
      h1: "Ein PDF unterschreiben",
      lead: "Zeichnen Sie Ihre Unterschrift auf die Seite, oder signieren Sie mit einem Zertifikat, damit jeder prüfen kann, dass sich das Dokument seitdem nicht geändert hat.",
      cta: "PDF zum Unterschreiben auswählen",
      steps: [
        { title: "PDF öffnen", body: "Wählen Sie das Dokument aus oder legen Sie es auf dieser Seite ab." },
        { title: "Unterschreiben", body: "Zeichnen Sie mit dem Stift, setzen Sie ein Bild Ihrer Unterschrift ein oder wählen Sie ein Zertifikat." },
        { title: "Speichern", body: "Speichern Sie das unterschriebene PDF auf Ihrem Gerät." },
      ],
      about: [
        "Ein PDF lässt sich auf zwei Arten unterschreiben. Eine gezeichnete Unterschrift ist ein Bild Ihrer Handschrift auf der Seite: Zeichnen Sie sie oder setzen Sie ein Bild davon ein. Eine digitale Signatur ist kryptografisch: Sie hält mit einem Zertifikat fest, wer signiert hat, und PDF-Reader können prüfen, dass sich seitdem nichts geändert hat.",
        "Verwenden Sie ein auf Sie ausgestelltes Zertifikat oder erstellen Sie auf der Seite Unterschreiben ein selbst signiertes. Ihr Zertifikat und sein Passwort werden auf Ihrem Gerät verwendet und nie hochgeladen, ob angemeldet oder nicht.",
      ],
      features: [
        { title: "Zeichnen", body: "Unterschreiben Sie mit Maus, Trackpad oder Finger, in jeder Farbe." },
        { title: "Digitale Signaturen", body: "Signieren oder zertifizieren Sie mit Ihrem eigenen .p12- oder .pfx-Zertifikat, oder erstellen Sie hier ein neues." },
        { title: "Signaturen prüfen", body: "Sehen Sie, ob die Signaturen eines Dokuments intakt sind und wer es signiert hat." },
      ],
      faq: [
        { q: "Was ist der Unterschied zwischen Zeichnen und einer digitalen Signatur?", a: "Eine gezeichnete Unterschrift ist ein Bild Ihrer Handschrift auf der Seite. Eine digitale Signatur ist kryptografisch: PDF-Reader können prüfen, wer signiert hat und ob sich danach etwas geändert hat." },
        { q: "Brauche ich zum Unterschreiben ein Zertifikat?", a: "Nur für eine digitale Signatur. Sie können ein auf Sie ausgestelltes verwenden oder auf der Seite Unterschreiben ein selbst signiertes erstellen. Eine gezeichnete Unterschrift braucht nichts." },
        { q: "Werden mein PDF oder mein Zertifikat hochgeladen?", a: `${upload} Ihr Zertifikat und sein Passwort werden nie hochgeladen, ob angemeldet oder nicht.` },
      ],
    },
    "redact-pdf": {
      name: "PDF schwärzen",
      action: "ein PDF schwärzen",
      title: "PDF schwärzen[[ – kostenlos]], Text dauerhaft entfernen | OnePDF",
      description:
        "Schwärzen Sie ein PDF[[ kostenlos]]: Text und Bilder abdecken und das Darunterliegende dauerhaft entfernen, sodass es weder kopierbar noch suchbar ist.",
      h1: "Ein PDF schwärzen",
      lead: "Schwärzen Sie Namen, Nummern und Bilder.",
      cta: "PDF auswählen",
      steps: [
        { title: "PDF öffnen", body: "Wählen Sie es aus oder legen Sie es auf dieser Seite ab." },
        { title: "Markieren, was weg soll", body: "Ziehen Sie Felder über den Text und die Bilder, die geschwärzt werden sollen." },
        { title: "Anwenden und speichern", body: "Anwenden entfernt den Inhalt und schreibt die Datei neu, damit keine Kopie übrig bleibt." },
      ],
      about: [
        "Ein schwarzes Rechteck über Text verdeckt ihn auf dem Bildschirm, aber die Wörter stehen meist noch in der Datei, wo jeder sie markieren, kopieren oder suchen kann. Echtes Schwärzen entfernt sie. OnePDF löscht Text und Bilder unter jedem Feld von der Seite und baut die Datei danach neu auf, damit keine frühere Version sie enthält.",
        "Jeder markierte Bereich wird vor dem Anwenden aufgelistet, Sie können sie also prüfen und einzelne entfernen. Das Schwärzen geschieht auf Ihrem Gerät; für größtmögliche Vertraulichkeit schwärzen Sie ohne Anmeldung, dann wird das ungeschwärzte Original nie in einem Konto gespeichert.",
      ],
      features: [
        { title: "Wirklich entfernt", body: "Die Wörter unter einer Schwärzung werden von der Seite gelöscht und lassen sich weder markieren noch kopieren noch suchen." },
        { title: "Keine versteckte Kopie", body: "Die Datei wird nach dem Schwärzen neu geschrieben, der Originaltext bleibt also in keiner früheren Version erhalten." },
        { title: "Vor dem Anwenden prüfen", body: "Jeder markierte Bereich wird aufgelistet; entfernen Sie einzelne, bevor Sie anwenden." },
      ],
      faq: [
        { q: "Ist geschwärzter Text wirklich weg?", a: "Ja. Text und Bilder unter jedem Feld werden von der Seite gelöscht, und die Datei wird neu aufgebaut, damit keine frühere Version sie enthält." },
        { q: "Kann ich eine Schwärzung rückgängig machen?", a: "Vor dem Anwenden ja: Markierungen lassen sich aus der Liste entfernen. Nach Anwenden und Speichern ist der Inhalt endgültig weg." },
        { q: "Wird mein PDF hochgeladen?", a: `${upload} Das ist bei einem Dokument, das Sie schwärzen, besonders wichtig: Angemeldet wird die Datei beim Öffnen ungeschwärzt in Ihrem Konto gespeichert und beim Speichern durch die geschwärzte Datei ersetzt. Damit das Original nicht in Ihr Konto kommt, schwärzen Sie ohne Anmeldung oder wählen Sie für die Datei „Nur auf diesem Gerät behalten“.` },
      ],
    },
    "watermark-pdf": {
      name: "Wasserzeichen",
      action: "einem PDF ein Wasserzeichen hinzufügen",
      title: "Wasserzeichen zu PDF hinzufügen[[ – kostenlos]] | OnePDF",
      description:
        "Versehen Sie ein PDF[[ kostenlos]] mit Wasserzeichen: VERTRAULICH, ENTWURF oder Ihr Logo auf jeder Seite, in Winkel und Deckkraft Ihrer Wahl. Ohne Upload.",
      h1: "Einem PDF ein Wasserzeichen hinzufügen",
      lead: "Setzen Sie Wörter oder ein Logo auf die Seiten: dezent, schräg, auf jeder Seite oder nur auf ausgewählten.",
      cta: "PDF auswählen",
      steps: [
        { title: "PDF öffnen", body: "Wählen Sie es aus oder legen Sie es hier ab." },
        { title: "Wasserzeichen einstellen", body: "Tippen Sie die Wörter oder wählen Sie ein Bild, dann stellen Sie Größe, Farbe, Winkel und Deckkraft ein." },
        { title: "Anwenden und speichern", body: "Das Wasserzeichen wird den Seiten hinzugefügt; speichern Sie, um es zu behalten." },
      ],
      about: [
        "Kennzeichnen Sie ein Dokument als VERTRAULICH oder ENTWURF, oder setzen Sie Ihr Logo auf jede Seite. Tippen Sie die Wörter oder wählen Sie ein PNG oder JPG, dann stellen Sie Größe, Farbe, Winkel und Deckkraft ein: schräg und dezent oder gerade und kräftig.",
        "Wenden Sie es auf alle Seiten oder einen Seitenbereich an. Ein mit OnePDF hinzugefügtes Wasserzeichen lässt sich mit OnePDF wieder entfernen, vor oder nach dem Speichern.",
      ],
      features: [
        { title: "Text oder Bild", body: "Wörter wie VERTRAULICH oder ENTWURF oder Ihr Logo als PNG oder JPG." },
        { title: "Winkel und Deckkraft nach Wahl", body: "Schräg, gerade oder dazwischen, so dezent oder kräftig, wie Sie möchten." },
        { title: "Alle Seiten oder einige", body: "Versehen Sie das ganze Dokument oder einen Seitenbereich mit Wasserzeichen." },
      ],
      faq: [
        { q: "Kann ich mein Logo als Wasserzeichen verwenden?", a: "Ja. Wählen Sie ein PNG oder JPG; transparente PNGs funktionieren am besten." },
        { q: "Kann ich ein Wasserzeichen später entfernen?", a: "Ein hier hinzugefügtes Wasserzeichen lässt sich mit OnePDF wieder entfernen, vor oder nach dem Speichern." },
        { q: "Wird mein PDF hochgeladen?", a: upload },
      ],
    },
    "add-page-numbers-to-pdf": {
      name: "Seitenzahlen einfügen",
      action: "einem PDF Seitenzahlen hinzufügen",
      title: "Seitenzahlen in PDF einfügen[[ – kostenlos]] | OnePDF",
      description:
        "Nummerieren Sie die Seiten eines PDFs[[ kostenlos]]: Position, erste Zahl und ein Präfix wie „Seite“ wählen. Auch Kopf- und Fußzeilen. Ohne Upload.",
      h1: "Seitenzahlen in ein PDF einfügen",
      lead: "Nummerieren Sie jede Seite: unten mittig, oben rechts oder wo Sie möchten, beginnend bei jeder Zahl.",
      cta: "PDF auswählen",
      steps: [
        { title: "PDF öffnen", body: "Wählen Sie es aus oder legen Sie es auf dieser Seite ab." },
        { title: "Stil wählen", body: "Position, erste Zahl, Präfix und Größe oder eine Kopf- und Fußzeile." },
        { title: "Anwenden und speichern", body: "Die Zahlen werden hinzugefügt; speichern Sie, um sie zu behalten." },
      ],
      about: [
        "Nummerieren Sie die Seiten oben oder unten, links, mittig oder rechts, beginnend bei jeder Zahl, auf Wunsch mit führenden Nullen wie 001 und mit einem Wort wie „Seite“ vor der Zahl.",
        "Wählen Sie, welche Seiten nummeriert werden, damit ein Deckblatt ohne Zahl bleiben kann, und fügen Sie zugleich eine Kopf- oder Fußzeile auf jeder Seite hinzu. Nummerieren nach dem Zusammenfügen ergibt eine durchgehende Folge über ehemals getrennte Dateien.",
      ],
      features: [
        { title: "Sechs Positionen", body: "Oben oder unten; links, mittig oder rechts." },
        { title: "Ihr eigenes Format", body: "Bei jeder Zahl beginnen, auf 001 auffüllen und Wörter wie „Seite“ voranstellen." },
        { title: "Kopf- und Fußzeilen", body: "Fügen Sie auch eine Textzeile oben oder unten auf jeder Seite hinzu." },
      ],
      faq: [
        { q: "Kann ich bei einer anderen Zahl als 1 beginnen?", a: "Ja. Legen Sie die erste Zahl fest und wählen Sie, welche Seiten nummeriert werden." },
        { q: "Wird mein PDF hochgeladen?", a: upload },
      ],
    },
    "merge-pdf": {
      name: "PDF zusammenfügen",
      action: "PDF-Dateien zusammenfügen",
      title: "PDF zusammenfügen[[ – kostenlos]], PDFs in Sekunden kombinieren | OnePDF",
      description:
        "Fügen Sie PDF-Dateien[[ kostenlos]] zu einer zusammen. In beliebiger Reihenfolge, in Sekunden, im Browser, Ihre Dateien werden also nie hochgeladen.",
      h1: "PDF-Dateien zusammenfügen",
      lead: "Kombinieren Sie mehrere PDFs in der Reihenfolge Ihrer Wahl zu einem Dokument.",
      cta: "PDF-Dateien auswählen",
      steps: [
        { title: "PDFs auswählen", body: "Wählen Sie zwei oder mehr Dateien auf einmal aus oder legen Sie sie auf dieser Seite ab." },
        { title: "In Reihenfolge bringen", body: "Die erste öffnet sich; die anderen warten in der Liste Zusammenfügen, wo Sie sie umordnen können." },
        { title: "Zusammenfügen und speichern", body: "Klicken Sie auf Zusammenfügen und speichern Sie dann das kombinierte PDF." },
      ],
      about: [
        "Das Zusammenfügen geschieht auf Ihrem Computer, es gibt also keinen Upload, auf den Sie warten, und keine Grenze für die Zahl der Dateien außer dem Speicher Ihres Geräts. Wählen Sie die PDFs zusammen aus: Die erste öffnet sich, die anderen warten in der Liste Zusammenfügen, wo Sie sie ordnen, bevor Sie auf Zusammenfügen klicken.",
        "Die erste Datei bleibt genau, wie sie war, und die Seiten der anderen werden dahinter angefügt, unabhängig von ihrer Seitengröße. Vor dem Speichern können Sie die Seiten des zusammengefügten Dokuments noch umordnen, drehen oder löschen, sie nummerieren oder das Dokument komprimieren.",
      ],
      features: [
        { title: "Beliebig viele Dateien", body: "Fügen Sie so viele PDFs zusammen, wie Sie möchten, mit beliebigen Seitengrößen." },
        { title: "Die erste Datei unverändert", body: "Das erste PDF bleibt genau, wie es war, und die Seiten der anderen Dateien werden dahinter angefügt." },
        { title: "Das Ergebnis bearbeiten", body: "Seiten des zusammengefügten PDFs vor dem Speichern umordnen, löschen oder drehen." },
      ],
      faq: [
        { q: "Gibt es eine Grenze, wie viele PDFs ich zusammenfügen kann?", a: "Keine feste Grenze, nur den Speicher Ihres Geräts. Das Zusammenfügen geschieht auf Ihrem Computer, nicht auf einem Server." },
        { q: "Kann ich die Reihenfolge ändern?", a: "Ja. Verschieben Sie Dateien vor dem Zusammenfügen in der Liste Zusammenfügen nach oben und unten, und Seiten danach im Bereich Seiten." },
        { q: "Werden meine Dateien hochgeladen?", a: upload },
      ],
    },
    "split-pdf": {
      name: "PDF teilen",
      action: "ein PDF teilen",
      title: "PDF teilen[[ – kostenlos]], Seiten in neue Dateien trennen | OnePDF",
      description:
        "Teilen Sie ein PDF[[ kostenlos]] in einzelne Dateien: jede Seite für sich oder Bereiche wie 1-3, 4-9. Läuft im Browser, ohne Upload.",
      h1: "Ein PDF teilen",
      lead: "Zerlegen Sie ein PDF in kleinere Dateien: eine pro Seite oder die Seitenbereiche, die Sie eingeben.",
      cta: "PDF auswählen",
      steps: [
        { title: "PDF öffnen", body: "Wählen Sie es aus oder legen Sie es auf dieser Seite ab." },
        { title: "Teilungsart wählen", body: "Jede Seite als eigene Datei oder Bereiche wie 1-3, 5, 8-10." },
        { title: "Dateien speichern", body: "Wählen Sie einen Ordner, und jeder Teil wird als eigenes PDF gespeichert." },
      ],
      about: [
        "Teilen Sie ein langes PDF in eine Datei pro Seite oder in die Bereiche, die Sie eingeben, etwa 1-3, 5, 8-10. Jeder Teil wird als eigenes PDF der Reihe nach nummeriert im Ordner Ihrer Wahl gespeichert, und das Original ändert sich nicht.",
        "So verschicken Sie am schnellsten ein einzelnes Kapitel, trennen gescannte Dokumente, die zusammen eingezogen wurden, oder holen die Seiten heraus, die jemand unterschreiben muss.",
      ],
      features: [
        { title: "Nach Seite oder Bereich", body: "Eine Datei pro Seite oder genau die Bereiche, die Sie eingeben." },
        { title: "Direkt in einen Ordner", body: "Alle Teile kommen der Reihe nach nummeriert in einen Ordner Ihrer Wahl." },
        { title: "Original unverändert", body: "Teilen schreibt neue Dateien; Ihr PDF ändert sich nicht." },
      ],
      faq: [
        { q: "Wie hole ich nur ein paar Seiten heraus?", a: "Geben Sie einen Bereich wie 2-4 ein und speichern Sie ihn, oder nutzen Sie Seiten extrahieren." },
        { q: "Wird mein PDF hochgeladen?", a: upload },
      ],
    },
    "compress-pdf": {
      name: "PDF komprimieren",
      action: "ein PDF komprimieren",
      title: "PDF komprimieren[[ – kostenlos]], Dateigröße verkleinern | OnePDF",
      description:
        "Komprimieren Sie ein PDF[[ kostenlos]], bis es klein genug für E-Mails ist. Drei Stufen, Text bleibt scharf. Nichts wird hochgeladen; es läuft auf Ihrem Gerät.",
      h1: "Ein PDF komprimieren",
      lead: "Verkleinern Sie ein PDF für E-Mail und Web und wählen Sie, wie stark Bilder komprimiert werden, während Text scharf bleibt.",
      cta: "PDF auswählen",
      steps: [
        { title: "PDF öffnen", body: "Wählen Sie es aus oder legen Sie es auf dieser Seite ab. Die aktuelle Größe wird angezeigt." },
        { title: "Stufe wählen", body: "Leicht lässt Bilder in voller Größe; Ausgewogen verkleinert sie; Am kleinsten ist für E-Mails." },
        { title: "Komprimieren und speichern", body: "Sehen Sie, wie viel kleiner es wurde, dann laden Sie es herunter oder speichern es." },
      ],
      about: [
        "Den größten Teil eines großen PDFs machen meist die Bilder aus: Scans, Fotos und Bilder in voller Kameraauflösung. OnePDF verkleinert und komprimiert sie neu, kürzt eingebettete Schriften auf die Buchstaben, die das Dokument verwendet, und entfernt doppelte Bilder und ungenutzte Objekte. Text und Vektorzeichnungen werden nie angefasst, sie bleiben also auf jeder Stufe scharf.",
        "Leicht lässt Bilder in voller Größe, Ausgewogen verkleinert sie, und Am kleinsten macht eine Datei für E-Mail und Web. Sie sehen vor dem Speichern, wie viel kleiner sie wurde, und wenn eine Stufe die Datei nicht verkleinert, bleibt sie genau, wie sie war.",
      ],
      features: [
        { title: "Text bleibt scharf", body: "Nur Bilder werden verkleinert und neu komprimiert; Text und Zeichnungen bleiben unberührt." },
        { title: "Schriften gekürzt", body: "Eingebettete Schriften werden auf die Buchstaben gekürzt, die das Dokument verwendet." },
        { title: "Doppeltes entfernt", body: "Wiederholte Bilder und ungenutzte Objekte werden aus der Datei entfernt." },
      ],
      faq: [
        { q: "Verringert das Komprimieren die Qualität?", a: "Text und Vektorzeichnungen behalten auf jeder Stufe volle Qualität. Bilder werden bei Ausgewogen und Am kleinsten stärker verkleinert und komprimiert." },
        { q: "Was, wenn die Datei nicht kleiner wird?", a: "Wenn eine Stufe die Datei nicht verkleinert, bleibt sie genau, wie sie war, und Sie können eine stärkere Stufe versuchen." },
        { q: "Wird mein PDF hochgeladen?", a: upload },
      ],
    },
    "rotate-pdf": {
      name: "PDF drehen",
      action: "PDF-Seiten drehen",
      title: "PDF drehen[[ – kostenlos]], Seiten drehen und speichern | OnePDF",
      description:
        "Drehen Sie PDF-Seiten[[ kostenlos]]: eine Seite oder das ganze Dokument um 90° drehen und so speichern. Läuft im Browser, ohne Upload.",
      h1: "PDF-Seiten drehen",
      lead: "Bringen Sie seitliche oder auf dem Kopf stehende Seiten in die richtige Lage: einzeln oder alle auf einmal, und speichern Sie sie so.",
      cta: "PDF auswählen",
      steps: [
        { title: "PDF öffnen", body: "Wählen Sie es aus oder legen Sie es auf dieser Seite ab." },
        { title: "Seiten drehen", body: "Drehen Sie im Bereich Seiten die angezeigte Seite nach links oder rechts." },
        { title: "Speichern", body: "Die Seiten bleiben gedreht, wo immer das PDF geöffnet wird." },
      ],
      about: [
        "Gescannte Seiten kommen oft seitlich oder auf dem Kopf heraus. Drehen Sie sie im Bereich Seiten einzeln, und die Drehung wird in die Datei geschrieben, jede Seite steht also in jedem Reader richtig, nicht nur auf Ihrem Bildschirm.",
        "Rückgängig funktioniert auch beim Drehen. Derselbe Bereich ordnet, kopiert und löscht Seiten, ein Scan lässt sich also in einem Durchgang in Ordnung bringen.",
      ],
      features: [
        { title: "In der Datei gespeichert", body: "Die Drehung wird ins PDF geschrieben, nicht nur in Ihre Ansicht." },
        { title: "Seite für Seite", body: "Drehen Sie nur die Seiten, die es brauchen." },
        { title: "Rückgängig", body: "Anders überlegt? Rückgängig funktioniert auch beim Drehen." },
      ],
      faq: [
        { q: "Bleibt die Drehung erhalten, wenn ich das PDF verschicke?", a: "Ja. Sie ist in der Datei gespeichert, jeder Reader zeigt die Seite also gedreht." },
        { q: "Wird mein PDF hochgeladen?", a: upload },
      ],
    },
    "delete-pdf-pages": {
      name: "PDF-Seiten löschen",
      action: "Seiten aus einem PDF löschen",
      title: "PDF-Seiten löschen[[ – kostenlos]], Seiten entfernen | OnePDF",
      description:
        "Löschen Sie Seiten aus einem PDF[[ kostenlos]]: leere, überzählige oder private Seiten entfernen und den Rest speichern. Im Browser; nichts wird hochgeladen.",
      h1: "Seiten aus einem PDF löschen",
      lead: "Entfernen Sie die Seiten, die Sie nicht brauchen, und behalten Sie den Rest.",
      cta: "PDF auswählen",
      steps: [
        { title: "PDF öffnen", body: "Wählen Sie es aus oder legen Sie es auf dieser Seite ab." },
        { title: "Seiten löschen", body: "Gehen Sie zu einer Seite und löschen Sie sie im Bereich Seiten." },
        { title: "Speichern", body: "Speichern Sie das PDF ohne diese Seiten." },
      ],
      about: [
        "Entfernen Sie leere Seiten aus einem Scan, das Deckblatt, das jemand hinzugefügt hat, oder Seiten mit Angaben, die Sie nicht verschicken möchten. Gehen Sie das Dokument durch und löschen Sie Seiten im Bereich Seiten; Rückgängig holt die falsche zurück, bis Sie speichern.",
        "Um von einem langen Dokument nur ein paar Seiten zu behalten, ist Seiten extrahieren schneller: Geben Sie die gewünschten Bereiche ein und speichern Sie sie als neue Datei.",
      ],
      features: [
        { title: "Seite für Seite", body: "Gehen Sie das Dokument durch und löschen Sie genau die Seiten, die Sie wählen." },
        { title: "Rückgängig", body: "Die falsche Seite gelöscht? Rückgängig holt sie zurück." },
        { title: "Oder nur einige behalten", body: "Um nur ein paar Seiten zu behalten, nutzen Sie Seiten extrahieren." },
      ],
      faq: [
        { q: "Kann ich eine gelöschte Seite zurückholen?", a: "Ja, mit Rückgängig, bis Sie speichern. Danach öffnen Sie die Originaldatei erneut." },
        { q: "Wird mein PDF hochgeladen?", a: upload },
      ],
    },
    "organize-pdf": {
      name: "PDF organisieren",
      action: "die Seiten eines PDFs organisieren",
      title: "PDF organisieren[[ – kostenlos]], Seiten umordnen und kopieren | OnePDF",
      description:
        "Organisieren Sie ein PDF[[ kostenlos]]: Seiten umordnen, leere Seiten einfügen, duplizieren, drehen und löschen, dann speichern. Im Browser, ohne Upload.",
      h1: "Die Seiten eines PDFs organisieren",
      lead: "Bringen Sie Seiten in die richtige Reihenfolge, fügen Sie leere Seiten ein, kopieren, drehen und löschen Sie sie: alles an einem Ort.",
      cta: "PDF auswählen",
      steps: [
        { title: "PDF öffnen", body: "Wählen Sie es aus oder legen Sie es auf dieser Seite ab." },
        { title: "Umordnen", body: "Verschieben Sie die angezeigte Seite nach vorn oder hinten, kopieren Sie sie, fügen Sie eine leere Seite ein, drehen oder löschen Sie sie." },
        { title: "Speichern", body: "Speichern Sie das neu geordnete PDF." },
      ],
      about: [
        "Im Bereich Seiten bringen Sie ein PDF in Ordnung: eine Seite nach vorn oder hinten verschieben, leere Seiten einfügen, eine Seite duplizieren, drehen oder löschen, mit Rückgängig bei jedem Schritt.",
        "Um Seiten aus anderen PDFs hinzuzunehmen, fügen Sie diese zuerst zusammen und ordnen dann alle Seiten hier. Das Ergebnis wird als ein PDF auf Ihrem Gerät gespeichert.",
      ],
      features: [
        { title: "Umordnen", body: "Verschieben Sie jede Seite im Dokument nach vorn oder hinten." },
        { title: "Einfügen und duplizieren", body: "Fügen Sie leere Seiten ein und kopieren Sie vorhandene." },
        { title: "Alle Seitenwerkzeuge zusammen", body: "Drehen und löschen im selben Bereich, mit Rückgängig bei jedem Schritt." },
      ],
      faq: [
        { q: "Kann ich Seiten aus anderen PDFs kombinieren?", a: "Ja. Fügen Sie mit PDF zusammenfügen andere Dateien hinzu und ordnen Sie deren Seiten dann hier." },
        { q: "Wird mein PDF hochgeladen?", a: upload },
      ],
    },
    "extract-pdf-pages": {
      name: "PDF-Seiten extrahieren",
      action: "Seiten aus einem PDF extrahieren",
      title: "PDF-Seiten extrahieren[[ – kostenlos]] | OnePDF",
      description:
        "Extrahieren Sie Seiten aus einem PDF[[ kostenlos]] in eine neue Datei: Bereiche wie 2-5, 9 eingeben und nur diese speichern. Privat: nichts wird hochgeladen.",
      h1: "Seiten aus einem PDF extrahieren",
      lead: "Speichern Sie nur die Seiten, die Sie brauchen, als neues PDF und lassen Sie das Original, wie es ist.",
      cta: "PDF auswählen",
      steps: [
        { title: "PDF öffnen", body: "Wählen Sie es aus oder legen Sie es auf dieser Seite ab." },
        { title: "Seiten eingeben", body: "Geben Sie im Bereich Teilen Bereiche wie 2-5, 9 ein." },
        { title: "Neues PDF speichern", body: "Die gewählten Seiten werden als eigene Datei gespeichert." },
      ],
      about: [
        "Geben Sie die Seiten ein, die Sie brauchen, als Einzelseiten und Bereiche wie 2-5, 9, und sie werden als neues PDF gespeichert. Mehrere Bereiche ergeben auf einmal mehrere Dateien, und das Original behält alle seine Seiten.",
        "Extrahieren und Teilen sind dasselbe Werkzeug: Teilen kann außerdem jede Seite als eigene Datei speichern.",
      ],
      features: [
        { title: "Genaue Bereiche", body: "Einzelseiten und Bereiche, in jeder Kombination." },
        { title: "Original unverändert", body: "Eine neue Datei wird geschrieben; Ihr PDF behält alle Seiten." },
        { title: "Mehrere auf einmal", body: "Mehrere Bereiche werden in einem Durchgang zu mehreren Dateien." },
      ],
      faq: [
        { q: "Was ist der Unterschied zwischen Extrahieren und Teilen?", a: "Es ist dasselbe Werkzeug: Extrahieren speichert die eingegebenen Bereiche, Teilen kann außerdem jede Seite als eigene Datei speichern." },
        { q: "Wird mein PDF hochgeladen?", a: upload },
      ],
    },
    "protect-pdf": {
      name: "PDF schützen",
      action: "ein PDF mit Passwort schützen",
      title: "PDF mit Passwort schützen[[ – kostenlos]], verschlüsseln | OnePDF",
      description:
        "Schützen Sie ein PDF[[ kostenlos]] mit einem Passwort: verschlüsselt, sodass es sich nur mit Ihrem Passwort öffnet. Auf Ihrem Gerät, die Datei verlässt es nie.",
      h1: "Ein PDF mit Passwort schützen",
      lead: "Sperren Sie ein PDF mit einem Passwort, damit nur die Personen es öffnen können, denen Sie es geben.",
      cta: "PDF auswählen",
      steps: [
        { title: "PDF öffnen", body: "Wählen Sie es aus oder legen Sie es auf dieser Seite ab." },
        { title: "Passwort festlegen", body: "Geben Sie es im Bereich Passwort zweimal ein." },
        { title: "Speichern", body: "Das gespeicherte PDF fragt vor dem Öffnen nach dem Passwort." },
      ],
      about: [
        "Ein hier festgelegtes Passwort verschlüsselt den Inhalt der Datei, das PDF lässt sich also in keinem Reader ohne es öffnen. Es ist keine bloße Markierung, die ein Reader ignorieren könnte.",
        "Passwort und Datei bleiben auf Ihrem Gerät. Bewahren Sie das Passwort gut auf: Es lässt sich nicht wiederherstellen, und gerade das macht es sicher. Um es später zu ändern oder zu entfernen, öffnen Sie das PDF mit dem Passwort und nutzen den Bereich Passwort.",
      ],
      features: [
        { title: "Verschlüsselt, nicht nur markiert", body: "Der Inhalt der Datei wird mit Ihrem Passwort verschlüsselt." },
        { title: "Später ändern oder entfernen", body: "Öffnen Sie es mit dem Passwort, um ein neues festzulegen oder es zu entfernen." },
        { title: "Privat von Grund auf", body: "Passwort und Datei verlassen nie Ihr Gerät." },
      ],
      faq: [
        { q: "Was, wenn ich das Passwort vergesse?", a: "Es lässt sich nicht wiederherstellen; gerade das macht es sicher. Bewahren Sie es an einem sicheren Ort auf." },
        { q: "Kann ich das Passwort später entfernen?", a: "Ja. Öffnen Sie das PDF mit seinem Passwort und entfernen Sie es im Bereich Passwort; siehe PDF entsperren." },
        { q: "Werden mein PDF oder mein Passwort hochgeladen?", a: upload },
      ],
    },
    "unlock-pdf": {
      name: "PDF entsperren",
      action: "das Passwort eines PDFs entfernen",
      title: "PDF entsperren[[ – kostenlos]], Passwort entfernen | OnePDF",
      description:
        "Entfernen Sie[[ kostenlos]] das Passwort eines PDFs, das Sie öffnen können: einmal eingeben und eine Kopie ohne Passwort speichern. Im Browser, ohne Upload.",
      h1: "Das Passwort eines PDFs entfernen",
      lead: "Öffnen Sie das PDF einmal mit seinem Passwort und speichern Sie eine Kopie ohne.",
      cta: "Gesperrtes PDF auswählen",
      steps: [
        { title: "PDF öffnen", body: "Wählen Sie es aus und geben Sie bei Nachfrage sein Passwort ein." },
        { title: "Passwort entfernen", body: "Entfernen Sie es im Bereich Passwort." },
        { title: "Speichern", body: "Die gespeicherte Kopie öffnet sich ohne Passwort." },
      ],
      about: [
        "Bei jedem Öffnen des eigenen Kontoauszugs oder der Gehaltsabrechnung ein Passwort einzutippen, nervt. Öffnen Sie das PDF einmal mit seinem Passwort, entfernen Sie es im Bereich Passwort und speichern Sie eine Kopie, die sich ohne öffnet. Seiten, Text, Formulare und Lesezeichen bleiben, wie sie waren.",
        "OnePDF knackt keine Passwörter: Sie müssen es kennen. Das Passwort wird auf Ihrem Gerät verwendet und nie irgendwohin geschickt.",
      ],
      features: [
        { title: "Für Dateien, die Sie öffnen können", body: "Sie brauchen das Passwort einmal; OnePDF knackt keine Passwörter." },
        { title: "Sonst ändert sich nichts", body: "Seiten, Text, Formulare und Lesezeichen bleiben, wie sie waren." },
        { title: "Auf Ihrem Gerät", body: "Das Passwort wird nie irgendwohin geschickt." },
      ],
      faq: [
        { q: "Kann OnePDF ein PDF ohne Passwort entsperren?", a: "Nein. Sie müssen das Passwort kennen, um die Datei zu öffnen; OnePDF speichert dann eine Kopie ohne." },
        { q: "Werden mein PDF oder mein Passwort hochgeladen?", a: upload },
      ],
    },
    "ocr-pdf": {
      name: "OCR für PDF",
      action: "ein gescanntes PDF per OCR erkennen",
      title: "OCR für PDF[[ – kostenlos]], gescannte PDFs bearbeitbar | OnePDF",
      description:
        "Erkennen Sie ein gescanntes PDF[[ kostenlos]] per OCR, um seine Wörter zu durchsuchen, zu kopieren und zu bearbeiten. Rund 50 Sprachen, auf Ihrem Gerät.",
      h1: "Ein gescanntes PDF per OCR erkennen",
      lead: "Erkennen Sie die Wörter auf gescannten Seiten und Fotos von Dokumenten.",
      cta: "Gescanntes PDF auswählen",
      steps: [
        { title: "Scan öffnen", body: "Wählen Sie das PDF oder ein Foto, das zum PDF wird." },
        { title: "Erkennen", body: "Klicken Sie auf Erkennen; die Wörter werden auf Ihrem Gerät gelesen, wenn möglich mit dem Grafikchip." },
        { title: "Bearbeiten oder umwandeln", body: "Klicken Sie auf ein Wort, um es zu bearbeiten, oder wandeln Sie das Dokument in Word, Excel oder Text um." },
      ],
      about: [
        "Eine gescannte Seite ist ein Bild von Text: Sie lässt sich weder durchsuchen noch kopieren noch bearbeiten. OCR, die optische Zeichenerkennung, findet die Wörter im Bild und fügt sie der Seite als Text hinzu. OnePDF führt die Erkennungsmodelle von PaddleOCR in Ihrem Browser auf Ihrem eigenen Gerät aus, in rund 50 Sprachen, darunter Englisch, Chinesisch, Japanisch, Französisch, Spanisch, Deutsch und Portugiesisch.",
        "Einmal erkannt, lassen sich die Wörter durchsuchen und kopieren, wie jeder andere Text bearbeiten und mit PDF in Word, Excel oder Text umwandeln. Auch Fotos von Dokumenten funktionieren: Ein Bild öffnet sich zuerst als PDF.",
      ],
      features: [
        { title: "Moderne Erkennung", body: "Die PP-OCRv6-Modelle von PaddleOCR, die Englisch, die meisten europäischen Sprachen, Chinesisch und Japanisch lesen." },
        { title: "Den Scan selbst bearbeiten", body: "Erkannte Wörter lassen sich direkt auf der gescannten Seite neu schreiben, das Papier dahinter bleibt." },
        { title: "Privat", body: "Die Erkennung läuft in Ihrem Browser; der Scan wird nie an einen OCR-Dienst hochgeladen." },
      ],
      faq: [
        { q: "Welche Sprachen unterstützt die OCR?", a: "Rund 50: Englisch, Chinesisch, Japanisch und Dutzende Sprachen in lateinischer Schrift wie Französisch, Spanisch, Deutsch und Portugiesisch. Die zu den Sprachen Ihres Browsers passenden Modelle werden für Sie ausgewählt. Buchstaben mit Punkt darunter, wie im Yoruba, werden noch nicht erkannt." },
        { q: "Läuft die OCR auf einem Server?", a: "Nein. Die Erkennungsmodelle laufen in Ihrem Browser auf Ihrem eigenen Gerät: Die Texterkennung nutzt nie einen Server, ob angemeldet oder nicht." },
        { q: "Kann ich einen Scan nach der OCR in Word umwandeln?", a: "Ja. Sind die Wörter erkannt, verwenden PDF in Word, Excel und Text sie." },
      ],
    },
  },
};
