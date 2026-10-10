/**
 * What the French pages say: the home page, every tool's page and the FAQ
 * (pages.ts, `SiteText`). The same claims as the English pages, no more.
 * `[[…]]` is price wording (site.ts, `priced`). Vous, as the app speaks.
 * The spaces before : ? ! ; and inside « » are non-breaking.
 */

import type { SiteText } from "../pages";

/** "Is my file uploaded?", the same words for every tool, as in English (pages.ts, `uploadAnswer`). */
const upload =
  "Seulement si vous vous connectez. Sans connexion, OnePDF ouvre votre fichier dans votre navigateur, sur votre propre appareil, et il n’est envoyé à aucun serveur. Connecté avec un compte TensorActivity, les fichiers que vous ouvrez sont aussi enregistrés dans votre compte, chiffrés, pour les retrouver sur tous les appareils où vous vous connectez.";

export const text: SiteText = {
  home: {
    title: "OnePDF – Éditeur et convertisseur PDF[[ gratuit]], sans envoi",
    description:
      "Modifiez, convertissez, fusionnez, compressez, signez et passez à l’OCR vos PDF[[ gratuitement]] dans votre navigateur. PDF en Word, Excel, PowerPoint et inversement.",
    h1: "Éditeur et convertisseur PDF[[ gratuit]] qui fonctionne sur votre appareil",
    lead: "Modifiez le texte d’un PDF, convertissez-le en Word, Excel et PowerPoint et inversement, fusionnez, divisez, compressez, signez, caviardez et reconnaissez les numérisations. Tout fonctionne dans votre navigateur, sur votre ordinateur ou votre téléphone, sans rien installer ni créer de compte.",
    reasons: [
      {
        title: "Vos fichiers restent chez vous",
        body: "Le moteur de OnePDF fonctionne dans votre navigateur : un PDF est ouvert, modifié et enregistré sur votre propre appareil. Sans connexion, rien n’est envoyé à aucun serveur, ce qui convient aux contrats, relevés bancaires, dossiers médicaux et à tout ce que vous ne confieriez pas à un site web.",
      },
      {
        title: "Modifiez le texte déjà présent",
        body: "Cliquez sur un paragraphe pour le réécrire dans la police, la taille et la couleur du document, ou déplacez-le ailleurs sur la page. Ce sont les mots eux-mêmes qui changent, pas un cadre blanc collé par-dessus.",
      },
      {
        title: "Des conversions qui restent modifiables",
        body: "PDF en Word donne de vrais paragraphes, PDF en Excel de vrais nombres en lignes et colonnes, et PDF en PowerPoint des zones de texte déplaçables. Word, Excel, PowerPoint, images et texte deviennent des PDF tout aussi facilement.",
      },
      {
        title: "Les numérisations deviennent du texte",
        body: "La reconnaissance de texte dans une cinquantaine de langues fonctionne aussi sur votre appareil : une page numérisée ou photographiée devient du texte que vous pouvez chercher, copier, modifier et convertir.",
      },
      {
        title: "Un caviardage qui supprime vraiment",
        body: "Caviarder supprime du fichier les mots et les images sous chaque cadre, puis le reconstruit : ce que vous avez masqué ne peut plus être copié, recherché ni récupéré dans une version antérieure.",
      },
      {
        title: "Fonctionne partout, n’ajoute rien",
        body: "Tout navigateur récent sous Windows, Mac, Linux, ChromeOS, Android ou iPhone. Aucun filigrane n’est ajouté à vos fichiers et, une fois chargé, OnePDF se rouvre sans connexion.",
      },
    ],
  },
  categories: {
    "Convert from PDF": "Convertir un PDF",
    "Convert to PDF": "Convertir en PDF",
    "Edit & sign": "Modifier et signer",
    Organize: "Organiser",
    "Security & scans": "Sécurité et numérisations",
  },
  faq: {
    name: "FAQ",
    title: "Questions fréquentes sur OnePDF | OnePDF",
    description:
      "Réponses sur OnePDF et chacun de ses outils : envoi des fichiers et confidentialité, modifier le texte d’un PDF, convertir, fusionner, compresser, signer, OCR.",
    h1: "Questions fréquentes",
    about: "À propos de OnePDF",
    free: {
      q: "OnePDF est-il gratuit ?",
      a: "Oui. Tous les outils de ce site fonctionnent dans votre navigateur sans compte ni inscription, et rien n’est facturé.",
    },
    general: [
      {
        q: "Mes fichiers sont-ils envoyés à un serveur ?",
        a: "Non. OnePDF fonctionne dans votre navigateur : vos fichiers sont ouverts, modifiés et convertis sur votre propre appareil. Une copie de chaque fichier ouvert est conservée dans ce navigateur pour que vous puissiez le rouvrir depuis Récents ; vous pouvez la retirer à tout moment.",
      },
      {
        q: "Puis-je modifier le texte existant d’un PDF ?",
        a: "Oui. Cliquez sur n’importe quel paragraphe pour le réécrire dans la police du document, ou faites-le glisser pour le déplacer. Pour modifier une page numérisée, passez-la d’abord à l’OCR.",
      },
      {
        q: "Quels formats OnePDF peut-il convertir ?",
        a: "PDF en Word (.docx), Excel (.xlsx), PowerPoint (.pptx), JPG, PNG, texte brut et Markdown, et Word, Excel (.xlsx, .xls, .ods), PowerPoint, JPG, PNG, texte et Markdown en PDF.",
      },
    ],
  },
  tools: {
    "pdf-to-word": {
      name: "PDF en Word",
      action: "convertir un PDF en Word",
      title: "PDF en Word[[ gratuit]] – Convertir en DOCX modifiable | OnePDF",
      description:
        "Convertissez un PDF en document Word modifiable[[ gratuitement]]. Polices, tailles, couleurs et mise en page conservées. Sans envoi ni inscription.",
      h1: "Convertir un PDF en Word",
      lead: "Transformez un PDF en .docx modifiable dans Word, Google Docs ou LibreOffice.",
      cta: "Choisir un PDF",
      steps: [
        { title: "Choisissez votre PDF", body: "Sélectionnez-le ou déposez-le n’importe où sur cette page. Il s’ouvre dans votre navigateur." },
        { title: "Convertissez en Word", body: "Word est déjà sélectionné dans le panneau Convertir. Cliquez sur Convertir." },
        { title: "Enregistrez le .docx", body: "Le fichier Word est enregistré sur votre appareil, prêt à être ouvert et modifié." },
      ],
      about: [
        "Un PDF ne se souvient pas de la façon dont il a été écrit. Il enregistre seulement où chaque morceau de texte a été dessiné sur la page : ni paragraphes, ni colonnes, ni styles. Pour vous donner un document Word exploitable, OnePDF reconstitue des paragraphes à partir de ces positions, retrouve la police, la taille et la couleur de chaque passage, et écrit chaque page comme une section d’un .docx de la taille de la page.",
        "La conversion se fait dans votre navigateur : contrats, CV et relevés sont convertis sans être envoyés nulle part. Une page numérisée n’a pas de texte à lire tant qu’elle n’est pas reconnue : passez-la d’abord à l’OCR et ses mots seront convertis comme les autres.",
      ],
      features: [
        { title: "Mise en forme conservée", body: "Chaque paragraphe garde sa police, sa taille, sa couleur, son gras, son italique, son soulignement et son alignement, et reste à sa place sur la page." },
        { title: "Une section par page", body: "Chaque page devient une section Word à sa propre taille : les pages A4, Lettre US et paysage restent comme elles étaient." },
        { title: "Colonnes et tableaux côte à côte", body: "Le texte disposé côte à côte (deux colonnes, cellules de tableau, libellé à côté de sa valeur) va dans un tableau sans bordures et reste modifiable." },
        { title: "Les numérisations aussi", body: "Passez d’abord un PDF numérisé à l’OCR et ses mots reconnus deviennent du vrai texte modifiable." },
      ],
      faq: [
        { q: "Le fichier Word est-il modifiable ?", a: "Oui. Le texte sort sous forme de vrais paragraphes Word, pas d’images de texte : vous pouvez le réécrire, changer son style et le remettre en page." },
        { q: "Sera-t-il identique au PDF ?", a: "Très proche. Un PDF enregistre où chaque ligne a été dessinée, pas comment le document a été construit : la mise en page est donc reconstruite à partir de la page. Word remplace les polices que vous n’avez pas par des polices proches, et les traits et formes dessinés sont omis ; le convertisseur vous le signale." },
        { q: "Puis-je convertir un PDF numérisé en Word ?", a: "Oui. Ouvrez-le, lancez l’OCR depuis la liste des outils pour reconnaître ses mots, puis convertissez-le. Sans OCR, une page numérisée devient une image." },
        { q: "Mon PDF est-il envoyé ?", a: upload },
        { q: "Est-ce compatible avec Google Docs et LibreOffice ?", a: "Oui. Le résultat est un fichier .docx standard, que Word, Google Docs, Pages et LibreOffice ouvrent." },
      ],
    },
    "pdf-to-excel": {
      name: "PDF en Excel",
      action: "convertir un PDF en Excel",
      title: "PDF en Excel[[ gratuit]] – Tableaux en XLSX | OnePDF",
      description:
        "Convertissez les tableaux d’un PDF en feuille Excel[[ gratuitement]]. Les mots vont en lignes et colonnes, les nombres restent des nombres. Aucun envoi.",
      h1: "Convertir un PDF en Excel",
      lead: "Sortez les tableaux d’un PDF vers un classeur .xlsx : chaque page une feuille, chaque nombre un vrai nombre.",
      cta: "Choisir un PDF",
      steps: [
        { title: "Choisissez votre PDF", body: "Un relevé, une facture, un rapport avec des tableaux : sélectionnez-le ou déposez-le ici." },
        { title: "Convertissez en Excel", body: "Excel est sélectionné dans le panneau Convertir. Cliquez sur Convertir." },
        { title: "Ouvrez le classeur", body: "Chaque page est une feuille, avec les mots dans les lignes et colonnes où ils se trouvaient." },
      ],
      about: [
        "Un tableau dans un PDF n’est qu’une série de mots placés en grille ; le fichier ne sait pas qu’ils forment un tableau. OnePDF regarde où se trouve chaque mot, transforme les espaces verticaux de la page en colonnes et les lignes en lignes, et écrit chaque page dans sa propre feuille d’un classeur .xlsx.",
        "Des montants comme 1 234,50, (12) et 45 % deviennent de vrais nombres avec la mise en forme de la page : vous pouvez les additionner et les trier tout de suite, tandis que des codes comme 007 restent du texte. Relevés bancaires et factures restent sur votre appareil : rien n’est envoyé pour les convertir.",
      ],
      features: [
        { title: "Lignes et colonnes tirées de la page", body: "Les mots sont rangés en lignes selon la ligne où ils se trouvent et en colonnes selon leur position sur la page : un tableau se lit comme un tableau." },
        { title: "Des nombres qu’on peut additionner", body: "1 234,50, (12) et 45 % deviennent les nombres qu’ils sont, avec la mise en forme de la page : les formules fonctionnent tout de suite." },
        { title: "En-têtes en gras conservés", body: "Le texte en gras sur la page est en gras dans sa cellule." },
      ],
      faq: [
        { q: "Les tableaux sont-ils détectés automatiquement ?", a: "Oui. L’outil regarde où se trouve chaque mot : les espaces verticaux deviennent des colonnes et les lignes des lignes. Le texte hors tableau est aussi repris, une ligne par ligne." },
        { q: "Les nombres sont-ils convertis en vrais nombres ?", a: "Oui, quand ils se lisent comme des nombres. Un code avec un zéro devant, comme 007, reste du texte pour ne pas être modifié, et un montant avec un symbole monétaire reste tel quel." },
        { q: "Peut-on convertir un relevé bancaire numérisé ?", a: "Passez-le d’abord à l’OCR pour reconnaître les mots, puis convertissez-le en Excel." },
        { q: "Mon PDF est-il envoyé ?", a: upload },
      ],
    },
    "pdf-to-powerpoint": {
      name: "PDF en PowerPoint",
      action: "convertir un PDF en PowerPoint",
      title: "PDF en PowerPoint[[ gratuit]] – Diapositives PPTX modifiables | OnePDF",
      description:
        "Convertissez un PDF en PowerPoint[[ gratuitement]] : chaque page devient une diapositive aux textes, images et formes modifiables. Aucun envoi.",
      h1: "Convertir un PDF en PowerPoint",
      lead: "Transformez chaque page d’un PDF en diapositive PowerPoint dont le texte, les images et les cadres restent déplaçables et modifiables.",
      cta: "Choisir un PDF",
      steps: [
        { title: "Choisissez votre PDF", body: "Une présentation reçue en PDF, un support, une affiche : sélectionnez-le ou déposez-le." },
        { title: "Convertissez en PowerPoint", body: "PowerPoint est sélectionné dans le panneau Convertir. Cliquez sur Convertir." },
        { title: "Modifiez vos diapositives", body: "Ouvrez le .pptx dans PowerPoint, Keynote ou Google Slides et changez ce que vous voulez." },
      ],
      about: [
        "Quelqu’un vous envoie une présentation en PDF et vous devez modifier une diapositive. OnePDF reconstruit chaque page en diapositive PowerPoint : chaque paragraphe devient une zone de texte dans sa police, sa taille et sa couleur, les photos et logos sont repris comme images d’origine, et les rectangles pleins et les traits droits deviennent des formes que vous pouvez recolorer.",
        "Les courbes et les dessins à main levée sont omis, et le convertisseur le signale, plutôt que d’aplatir toute la diapositive en image. Ouvrez le .pptx dans PowerPoint, Keynote ou Google Slides et modifiez-le comme d’habitude.",
      ],
      features: [
        { title: "Des zones de texte là où était le texte", body: "Chaque paragraphe devient une zone de texte à sa place sur la diapositive, dans sa police, sa taille et sa couleur." },
        { title: "Les images restent des images", body: "Photos et logos sont repris comme images d’origine, pas comme captures de la page." },
        { title: "Cadres et traits en formes", body: "Les rectangles pleins et les traits droits deviennent des formes PowerPoint que vous pouvez recolorer et redimensionner." },
      ],
      faq: [
        { q: "Puis-je modifier les diapositives ?", a: "Oui. Le texte est dans de vraies zones de texte et les images sont de vraies images : tout peut être déplacé, remis en forme et réécrit." },
        { q: "Que deviennent les pages de tailles différentes ?", a: "Une présentation n’a qu’une taille de diapositive : les pages d’une autre taille sont mises à l’échelle et centrées. Le convertisseur le signale." },
        { q: "Les dessins courbes sont-ils conservés ?", a: "Les rectangles et les traits droits, oui. Les courbes et les dessins à main levée sont omis, et le convertisseur le signale." },
        { q: "Mon PDF est-il envoyé ?", a: upload },
      ],
    },
    "pdf-to-jpg": {
      name: "PDF en JPG",
      action: "convertir un PDF en JPG",
      title: "PDF en JPG[[ gratuit]] – Enregistrer les pages en images | OnePDF",
      description:
        "Convertissez les pages d’un PDF en images JPG[[ gratuitement]], une image par page à 144 ppp. Dans votre navigateur ; votre PDF n’est jamais envoyé.",
      h1: "Convertir un PDF en JPG",
      lead: "Enregistrez les pages d’un PDF en images JPG : toutes les pages, ou seulement celle dont vous avez besoin.",
      cta: "Choisir un PDF",
      steps: [
        { title: "Choisissez votre PDF", body: "Sélectionnez le fichier ou déposez-le sur cette page." },
        { title: "Choisissez les pages", body: "Toutes, ou seulement celle affichée. JPG est déjà sélectionné." },
        { title: "Enregistrez les images", body: "Choisissez un dossier : chaque page est enregistrée dans son propre .jpg." },
      ],
      about: [
        "Chaque page est dessinée à 144 points par pouce, soit deux fois sa taille à l’écran à 100 %, puis enregistrée en JPG : une page A4 fait environ 1190 × 1684 pixels. C’est assez net pour des diapositives, des documents et des messages, et assez léger pour être envoyé.",
        "Enregistrez toutes les pages dans un dossier, numérotées dans l’ordre, ou seulement la page affichée. Pour du texte, des graphiques et des dessins au trait qui doivent rester parfaitement nets, choisissez plutôt PNG dans le même panneau.",
      ],
      features: [
        { title: "Net à 144 ppp", body: "Deux fois la résolution de l’écran : net sur les téléphones et dans les documents, assez léger pour être envoyé." },
        { title: "Toutes les pages ou une seule", body: "Enregistrez un document entier dans un dossier, ou seulement la page affichée." },
        { title: "Besoin de transparence ou d’un texte plus net ?", body: "Choisissez PNG dans le même panneau : sans perte, et idéal pour le texte et les schémas." },
      ],
      faq: [
        { q: "Quelle est la résolution des images ?", a: "144 points par pouce : une page A4 fait environ 1190 × 1684 pixels." },
        { q: "JPG ou PNG ?", a: "JPG donne des fichiers plus légers, adaptés aux photos et aux numérisations. PNG est sans perte et garde le texte et les dessins au trait parfaitement nets. Les deux sont dans le panneau Convertir." },
        { q: "Mon PDF est-il envoyé ?", a: upload },
      ],
    },
    "pdf-to-png": {
      name: "PDF en PNG",
      action: "convertir un PDF en PNG",
      title: "PDF en PNG[[ gratuit]] – Images nettes sans perte | OnePDF",
      description:
        "Convertissez les pages d’un PDF en images PNG sans perte[[ gratuitement]]. Le texte et les dessins restent nets. Dans votre navigateur, sans envoi.",
      h1: "Convertir un PDF en PNG",
      lead: "Enregistrez des pages PDF en images PNG sans perte : le bon choix pour le texte, les graphiques et les schémas.",
      cta: "Choisir un PDF",
      steps: [
        { title: "Choisissez votre PDF", body: "Sélectionnez-le ou déposez-le n’importe où sur cette page." },
        { title: "Choisissez les pages", body: "Toutes, ou celle affichée. PNG est déjà sélectionné." },
        { title: "Enregistrez les images", body: "Chaque page est enregistrée dans son propre fichier .png." },
      ],
      about: [
        "Le PNG est sans perte : lettres, traits et aplats de couleur sortent exactement comme ils ont été dessinés, sans le flou que la compression JPG ajoute sur les bords. C’est le bon format pour des pages de texte, des graphiques, des schémas et des captures à insérer dans une présentation, un wiki ou un outil de conception.",
        "Les pages sont dessinées à 144 points par pouce et enregistrées une par fichier dans le dossier de votre choix. OnePDF lit et dessine votre PDF dans votre navigateur : il n’est jamais envoyé.",
      ],
      features: [
        { title: "Sans perte", body: "Aucun artefact de compression autour des lettres ou des traits, même en zoomant de près." },
        { title: "Conçu pour les présentations et les documents", body: "Insérez une page directement dans une présentation, un wiki ou un outil de conception." },
        { title: "Tout le document d’un coup", body: "Enregistrez toutes les pages dans le dossier de votre choix, numérotées dans l’ordre." },
      ],
      faq: [
        { q: "Pourquoi PNG plutôt que JPG ?", a: "Le PNG garde le texte, les graphiques et les dessins au trait parfaitement nets. Les fichiers JPG sont plus légers et mieux adaptés aux photos." },
        { q: "Quelle taille font les images ?", a: "Les pages sont dessinées à 144 points par pouce, soit deux fois leur taille à l’écran à 100 %." },
        { q: "Mon PDF est-il envoyé ?", a: upload },
      ],
    },
    "pdf-to-text": {
      name: "PDF en texte",
      action: "convertir un PDF en texte ou Markdown",
      title: "PDF en texte[[ gratuit]] – Extraire le texte ou du Markdown | OnePDF",
      description:
        "Extrayez le texte d’un PDF en texte brut ou Markdown[[ gratuitement]], dans l’ordre de lecture, colonnes comprises. Les numérisations après OCR. Sans envoi.",
      h1: "Convertir un PDF en texte ou Markdown",
      lead: "Sortez les mots d’un PDF dans l’ordre où on les lit : en texte brut, ou en Markdown avec ses titres et ses listes.",
      cta: "Choisir un PDF",
      steps: [
        { title: "Choisissez votre PDF", body: "Sélectionnez-le ou déposez-le sur cette page." },
        { title: "Texte ou Markdown", body: "Texte brut est sélectionné ; passez à Markdown pour garder titres, gras, listes et tableaux." },
        { title: "Enregistrez le fichier", body: "Un fichier .txt ou .md est enregistré sur votre appareil." },
      ],
      about: [
        "Copier le texte d’un PDF mélange souvent les lignes de deux colonnes, car un PDF stocke le texte dans l’ordre où il a été dessiné, pas dans l’ordre de lecture. OnePDF détermine d’abord l’ordre de lecture : les colonnes une par une, les blocs côte à côte gardés ensemble.",
        "Enregistrez-le en texte brut, ou en Markdown qui garde les titres (repérés au texte plus grand que le corps), le gras, l’italique, les listes et les tableaux simples. C’est un moyen rapide de faire passer un document dans une application de notes, un wiki ou un prompt.",
      ],
      features: [
        { title: "Ordre de lecture, pas de dessin", body: "Les colonnes sont lues une par une et les blocs côte à côte restent ensemble : les paragraphes ne s’entremêlent pas." },
        { title: "Du Markdown qui garde la structure", body: "Les titres viennent du texte plus grand que le corps, et le gras, l’italique, les listes et les tableaux simples sont conservés." },
        { title: "Les pages numérisées aussi", body: "Passez d’abord l’OCR et les mots reconnus sont inclus." },
      ],
      faq: [
        { q: "Est-ce que ça marche avec les PDF numérisés ?", a: "Oui, une fois la numérisation reconnue par OCR. Sans OCR, une page numérisée n’a pas de texte à extraire, et le convertisseur indique lesquelles." },
        { q: "Que garde le Markdown ?", a: "Les titres, le gras et l’italique, les listes à puces et numérotées, et le texte côte à côte sous forme de tableaux. Les polices, couleurs et positions ne font pas partie du Markdown." },
        { q: "Mon PDF est-il envoyé ?", a: upload },
      ],
    },
    "word-to-pdf": {
      name: "Word en PDF",
      action: "convertir un Word en PDF",
      title: "Word en PDF[[ gratuit]] – Convertir un DOCX en PDF | OnePDF",
      description:
        "Convertissez des documents Word en PDF[[ gratuitement]] : titres, listes, tableaux, images et formats de page conservés, toutes langues. Sans envoi.",
      h1: "Convertir un Word en PDF",
      lead: "Transformez un .docx en PDF identique sur tous les appareils, avec ses styles, listes, tableaux et images.",
      cta: "Choisir un fichier Word",
      steps: [
        { title: "Choisissez votre .docx", body: "Sélectionnez le document Word ou déposez-le ici." },
        { title: "Il devient un PDF", body: "Le document est mis en page page par page et s’ouvre en PDF à vérifier." },
        { title: "Enregistrez-le", body: "Cliquez sur Enregistrer pour garder le PDF, ou modifiez-le d’abord avec n’importe quel outil." },
      ],
      about: [
        "OnePDF met en page un .docx page par page dans votre navigateur en suivant les styles du document : titres, polices, tailles, couleurs, puces et numérotation, tableaux avec cellules fusionnées et trame de fond, images à leur place. Le texte de toutes les écritures est composé correctement, y compris l’arabe, l’hébreu, le hindi et le chinois.",
        "Si une police du document n’est pas sur votre appareil, la plus proche du même type est utilisée et on vous dit laquelle. Les en-têtes et pieds de page ne sont pas encore repris, et le convertisseur le signale. Le PDF s’ouvre dans l’éditeur : vous pouvez le vérifier, le signer ou le fusionner avec d’autres fichiers avant de l’enregistrer.",
      ],
      features: [
        { title: "Styles et listes", body: "Titres, polices, tailles, couleurs, puces et listes numérotées suivent les styles du document." },
        { title: "Tableaux et images", body: "Les tableaux gardent leurs colonnes, cellules fusionnées et trames ; les images JPEG et PNG restent à leur place." },
        { title: "Toutes les écritures", body: "Arabe, hébreu, hindi, chinois, yoruba : le texte de toute langue est composé et dessiné correctement." },
      ],
      faq: [
        { q: "Quels fichiers Word puis-je convertir ?", a: "Tout .docx, le format de Word depuis 2007. Pour un ancien .doc, ouvrez-le dans Word, enregistrez-le en .docx, puis convertissez-le." },
        { q: "Mes polices seront-elles conservées ?", a: "Les polices du document sont utilisées quand cet appareil les possède. Sinon, la plus proche du même type (à empattement, sans empattement ou à chasse fixe) est utilisée, et le convertisseur indique les polices remplacées." },
        { q: "Les en-têtes et pieds de page sont-ils inclus ?", a: "Pas encore. Le texte, les tableaux, les listes et les images le sont ; le convertisseur signale quand un document a des en-têtes ou pieds de page omis." },
        { q: "Mon document est-il envoyé ?", a: upload },
      ],
    },
    "excel-to-pdf": {
      name: "Excel en PDF",
      action: "convertir un Excel en PDF",
      title: "Excel en PDF[[ gratuit]] – Convertir un XLSX en PDF | OnePDF",
      description:
        "Convertissez des feuilles Excel en PDF[[ gratuitement]] : .xlsx, .xls et .ods. Chaque feuille imprimée en grille nette, ajustée à la page. Aucun envoi.",
      h1: "Convertir un Excel en PDF",
      lead: "Imprimez un classeur en PDF : chaque feuille en grille soignée, en paysage ou ajustée quand elle est large.",
      cta: "Choisir une feuille de calcul",
      steps: [
        { title: "Choisissez votre feuille de calcul", body: "Un fichier .xlsx, .xlsm, .xls ou OpenDocument .ods." },
        { title: "Elle devient un PDF", body: "Chaque feuille est imprimée à son tour, avec son nom en haut quand il y en a plusieurs." },
        { title: "Enregistrez-le", body: "Cliquez sur Enregistrer pour garder le PDF." },
      ],
      about: [
        "Une feuille de calcul tient rarement seule sur une page. OnePDF imprime chaque feuille en grille nette, passe les feuilles larges en paysage ou les ajuste, et poursuit les très larges sur la page suivante. Les nombres sont alignés à droite et le texte à gauche, et un texte long déborde sur les cellules vides voisines, comme dans Excel.",
        "Il lit les .xlsx, .xlsm et .xlsb, l’ancien .xls et le .ods OpenDocument de LibreOffice. Les valeurs s’affichent comme avec le format Standard d’Excel, les dates en année-mois-jour ; les couleurs de cellule, les bordures et les graphiques ne sont pas encore repris, et le convertisseur le signale.",
      ],
      features: [
        { title: "Ajusté à la page", body: "Les feuilles larges passent en paysage ou sont réduites ; les très larges poursuivent leurs colonnes sur la page suivante." },
        { title: "Se lit comme Excel", body: "Nombres à droite, texte à gauche, texte long débordant sur les cellules vides voisines, comme dans Excel." },
        { title: "Formats anciens et ouverts", body: "Les .xls d’Excel 97–2003 et les .ods de LibreOffice se convertissent aussi bien que les .xlsx." },
      ],
      faq: [
        { q: "Quels formats de feuille de calcul sont pris en charge ?", a: ".xlsx, .xlsm, .xlsb, l’ancien .xls et le .ods OpenDocument." },
        { q: "Les couleurs de cellule et les formats de nombre sont-ils conservés ?", a: "Les valeurs s’affichent comme avec le format Standard d’Excel, et les dates en année-mois-jour. Les couleurs de cellule, bordures, polices et graphiques ne sont pas encore repris, et le convertisseur le signale." },
        { q: "Ma feuille de calcul est-elle envoyée ?", a: upload },
      ],
    },
    "powerpoint-to-pdf": {
      name: "PowerPoint en PDF",
      action: "convertir un PowerPoint en PDF",
      title: "PowerPoint en PDF[[ gratuit]] – Diapositives PPTX en PDF | OnePDF",
      description:
        "Convertissez des présentations PowerPoint en PDF[[ gratuitement]] : une page par diapositive avec thème, mise en page, texte et images. Sans envoi.",
      h1: "Convertir un PowerPoint en PDF",
      lead: "Partagez une présentation en PDF lisible par tous : une page par diapositive, avec les couleurs du thème, les polices, les puces et les images.",
      cta: "Choisir une présentation",
      steps: [
        { title: "Choisissez votre .pptx", body: "Sélectionnez la présentation ou déposez-la sur cette page." },
        { title: "Elle devient un PDF", body: "Chaque diapositive visible devient une page de la taille de la diapositive." },
        { title: "Enregistrez-le", body: "Cliquez sur Enregistrer pour garder le PDF, ou fusionnez-le d’abord avec d’autres fichiers." },
      ],
      about: [
        "Un PDF s’ouvre de la même façon sur tous les appareils : c’est la façon sûre d’envoyer des diapositives. OnePDF dessine chaque diapositive visible comme une page de sa taille, avec les couleurs du thème, les polices, les espaces réservés, les puces, les arrière-plans et les images issus de la diapositive, de sa disposition et de son masque, comme PowerPoint les dessine.",
        "Rectangles, cadres arrondis, ellipses, flèches, traits et tableaux gardent leurs remplissages et contours. Les diapositives masquées sont ignorées, comme quand PowerPoint imprime. Les graphiques et les SmartArt ne sont pas encore dessinés, et le convertisseur indique combien ont été omis.",
      ],
      features: [
        { title: "Thèmes et dispositions", body: "Espaces réservés, styles de texte, puces, couleurs d’arrière-plan et images viennent de la diapositive, de sa disposition et de son masque, comme PowerPoint les dessine." },
        { title: "Formes et tableaux", body: "Rectangles, cadres arrondis, ellipses, flèches, traits et tableaux sont dessinés avec leurs remplissages et contours." },
        { title: "Diapositives masquées ignorées", body: "Les diapositives que vous avez masquées sont laissées de côté, comme PowerPoint le fait à l’impression." },
      ],
      faq: [
        { q: "Les animations ou les notes du présentateur sont-elles incluses ?", a: "Non. Un PDF n’a pas d’animations, et les notes du présentateur ne sont pas imprimées sur les diapositives." },
        { q: "Les graphiques sont-ils convertis ?", a: "Pas encore. Les graphiques et les diagrammes SmartArt sont omis, et le convertisseur indique combien." },
        { q: "Ma présentation est-elle envoyée ?", a: upload },
      ],
    },
    "jpg-to-pdf": {
      name: "JPG en PDF",
      action: "convertir des JPG en PDF",
      title: "JPG en PDF[[ gratuit]] – Réunir des photos en un PDF | OnePDF",
      description:
        "Convertissez des photos JPG en PDF[[ gratuitement]]. Plusieurs images deviennent un seul PDF, une par page, dans le bon sens. Rien ne quitte votre appareil.",
      h1: "Convertir des JPG en PDF",
      lead: "Réunissez photos, numérisations et captures dans un seul PDF : une page par image, chacune dans le bon sens.",
      cta: "Choisir des images",
      steps: [
        { title: "Choisissez vos images", body: "Sélectionnez un ou plusieurs fichiers JPG ou PNG, ou déposez-les ici." },
        { title: "Elles deviennent un PDF", body: "Chaque image est une page, à sa taille et orientée comme l’appareil photo était tenu." },
        { title: "Enregistrez-le", body: "Cliquez sur Enregistrer, ou modifiez, réorganisez ou compressez-le d’abord." },
      ],
      about: [
        "Vous photographiez un reçu, un formulaire signé ou un tableau blanc et vous obtenez un JPG, alors qu’on vous a demandé un PDF. Choisissez une image ou plusieurs : chacune devient une page d’un même PDF, à sa taille et orientée comme l’appareil était tenu, pas comme le capteur l’a enregistrée.",
        "Avant d’enregistrer, vous pouvez réorganiser les pages, ajouter du texte, compresser le fichier pour l’e-mail ou lancer l’OCR pour rendre les mots des photos recherchables et copiables. Vos photos sont lues par votre navigateur et jamais envoyées.",
      ],
      features: [
        { title: "Dans le bon sens", body: "Les photos prises de côté au téléphone sont tournées comme elles ont été prises, pas comme le capteur les a enregistrées." },
        { title: "Plusieurs images, un PDF", body: "Choisissez-en autant que vous voulez ; chacune devient une page, dans l’ordre choisi." },
        { title: "Modifiez avant d’enregistrer", body: "Ajoutez du texte, réorganisez les pages, passez à l’OCR un document photographié ou compressez-le pour l’e-mail." },
      ],
      faq: [
        { q: "Puis-je réunir plusieurs images dans un seul PDF ?", a: "Oui. Sélectionnez-les toutes en même temps et chacune devient une page du même PDF." },
        { q: "Puis-je rendre recherchables les mots d’une photo ?", a: "Oui. Après la conversion, lancez l’OCR depuis la liste des outils pour reconnaître le texte." },
        { q: "Mes photos sont-elles envoyées ?", a: upload },
      ],
    },
    "png-to-pdf": {
      name: "PNG en PDF",
      action: "convertir des PNG en PDF",
      title: "PNG en PDF[[ gratuit]] – Convertir des images en PDF | OnePDF",
      description:
        "Convertissez des images PNG en PDF[[ gratuitement]], transparence comprise. Réunissez-en plusieurs en un seul document. Dans votre navigateur, sans envoi.",
      h1: "Convertir des PNG en PDF",
      lead: "Créez un PDF à partir de captures, de schémas et d’autres images PNG : une page chacune, pixel pour pixel.",
      cta: "Choisir des images",
      steps: [
        { title: "Choisissez vos images", body: "Sélectionnez un ou plusieurs fichiers PNG (ou JPG)." },
        { title: "Elles deviennent un PDF", body: "Chaque image est une page à sa propre taille." },
        { title: "Enregistrez-le", body: "Cliquez sur Enregistrer pour garder le PDF." },
      ],
      about: [
        "Les images PNG entrent dans le PDF pixel pour pixel : rien n’est recompressé, donc captures et schémas restent exactement aussi nets, et les zones transparentes restent transparentes sur la page.",
        "Choisissez plusieurs images, PNG et JPG ensemble, et chacune devient une page à sa taille dans un seul document. Si le résultat est plus lourd que nécessaire, Compresser un PDF peut l’alléger ensuite.",
      ],
      features: [
        { title: "Sans perte", body: "Les pixels PNG sont intégrés tels quels, sans recompression." },
        { title: "Transparence conservée", body: "Les zones transparentes restent transparentes sur la page." },
        { title: "Des captures aux documents", body: "Transformez une série de captures en un PDF à envoyer ou imprimer." },
      ],
      faq: [
        { q: "La qualité des images est-elle réduite ?", a: "Non. Les images PNG sont intégrées sans recompression. Utilisez Compresser ensuite si vous voulez un fichier plus léger." },
        { q: "Puis-je mélanger PNG et JPG ?", a: "Oui. Choisissez les deux types ensemble et chacun devient une page." },
        { q: "Mes images sont-elles envoyées ?", a: upload },
      ],
    },
    "text-to-pdf": {
      name: "Texte en PDF",
      action: "convertir du texte ou du Markdown en PDF",
      title: "Texte en PDF[[ gratuit]] – TXT et Markdown en PDF | OnePDF",
      description:
        "Convertissez un fichier .txt ou Markdown en PDF[[ gratuitement]]. Titres, gras, italique et listes Markdown sont mis en forme comme il faut. Sans envoi.",
      h1: "Convertir du texte ou du Markdown en PDF",
      lead: "Transformez un fichier texte brut ou Markdown en PDF propre et paginé.",
      cta: "Choisir un fichier texte",
      steps: [
        { title: "Choisissez votre fichier", body: "Un fichier .txt, .md ou .markdown." },
        { title: "Il devient un PDF", body: "Titres, mises en valeur et listes Markdown sont mis en page ; le texte brut garde ses lignes." },
        { title: "Enregistrez-le", body: "Cliquez sur Enregistrer pour garder le PDF." },
      ],
      about: [
        "Un fichier .txt garde ses lignes telles quelles, sur des pages propres aux marges régulières qui se coupent au bon endroit. Un fichier Markdown est mis en forme : les titres deviennent des titres, la mise en valeur du gras et de l’italique, et les listes des listes, au lieu d’afficher les symboles tapés.",
        "Chaque paragraphe du PDF est du vrai texte : il reste recherchable et copiable, et peut être réécrit ou remis en forme ensuite avec Modifier un PDF.",
      ],
      features: [
        { title: "Mise en forme Markdown", body: "Titres, gras, italique et listes sont mis en forme, pas affichés comme des symboles." },
        { title: "Des pages qui s’enchaînent", body: "Les longs fichiers se répartissent sur des pages aux marges régulières." },
        { title: "Modifiable ensuite", body: "Chaque paragraphe du PDF peut ensuite être réécrit ou remis en forme avec Modifier un PDF." },
      ],
      faq: [
        { q: "Le Markdown est-il pris en charge ?", a: "Oui. Les titres, le gras, l’italique et les listes des fichiers .md et .markdown sont mis en forme." },
        { q: "Mon fichier est-il envoyé ?", a: upload },
      ],
    },
    "create-pdf": {
      name: "Créer un PDF",
      action: "créer un PDF à partir de zéro",
      title: "Créer un PDF en ligne[[ gratuit]] – Rédiger un nouveau PDF | OnePDF",
      description:
        "Rédigez un nouveau PDF à partir de zéro dans votre navigateur[[, gratuitement]] : titres, listes, tableaux, liens et images en A4 ou Lettre US. Ou des pages blanches.",
      h1: "Créer un PDF à partir de zéro",
      lead: "Rédigez un document et faites-en un PDF, ou partez de pages blanches et placez-y ce que vous voulez.",
      cta: "Commencer à écrire",
      steps: [
        { title: "Écrivez", body: "Tapez votre document : titres, gras et couleurs, listes, tableaux, liens et images, au format de papier de votre choix." },
        { title: "Créez le PDF", body: "Cliquez sur Créer le PDF. Les pages sont mises en page et le PDF s’ouvre dans l’éditeur, où tous les autres outils fonctionnent." },
        { title: "Enregistrez-le", body: "Enregistrez le PDF, ou téléchargez ce que vous avez écrit en document Word pour le reprendre plus tard." },
      ],
      about: [
        "Tous les PDF ne naissent pas d’un autre fichier. Rédigez-en un ici comme dans un traitement de texte : titres, gras et couleurs, listes, tableaux, liens et images, en A4, Lettre US, Légal US ou A5, en portrait ou en paysage, avec les marges de votre choix. Cliquez sur Créer le PDF et les pages sont mises en page dans votre navigateur.",
        "Le PDF s’ouvre dans l’éditeur, où tous les autres outils fonctionnent, et ce que vous avez écrit peut aussi être téléchargé en document Word pour le reprendre plus tard. Ou partez de pages blanches et placez du texte, des images, des formes et des signatures où vous voulez. Votre brouillon est conservé dans ce navigateur pendant que vous écrivez : recharger la page ne le perd pas.",
      ],
      features: [
        { title: "Un vrai document, pas une image", body: "Le texte du PDF est du vrai texte : il peut être recherché, copié et modifié à nouveau." },
        { title: "Papier et marges", body: "A4, Lettre US, Légal US ou A5, en portrait ou en paysage, avec les marges de votre choix." },
        { title: "Des pages blanches aussi", body: "Partez d’autant de pages vides que nécessaire, puis ajoutez texte, images, formes et signatures avec les outils de l’éditeur." },
        { title: "Aussi en Word", body: "Ce que vous écrivez peut être téléchargé en .docx, à ouvrir dans Word, Google Docs ou LibreOffice." },
      ],
      faq: [
        { q: "Puis-je créer un PDF sans Word ?", a: "Oui. Écrivez-le ici et cliquez sur Créer le PDF : OnePDF met les pages en forme dans votre navigateur. Rien d’autre n’est nécessaire." },
        { q: "Puis-je ajouter des images et des tableaux ?", a: "Oui. Insérez une image depuis votre appareil, ou un tableau avec autant de lignes et de colonnes que nécessaire. Les deux sont conservés dans le PDF." },
        { q: "Puis-je partir d’un PDF vierge ?", a: "Oui. Choisissez Pages blanches, leur nombre et leur format, et le PDF vide s’ouvre dans l’éditeur pour y ajouter texte, images, formes ou une signature." },
        { q: "Ce que j’écris est-il envoyé ?", a: upload },
      ],
    },
    "edit-pdf": {
      name: "Modifier un PDF",
      action: "modifier le texte d’un PDF",
      title: "Modifier un PDF en ligne[[ gratuit]] – Changer le texte d’un PDF | OnePDF",
      description:
        "Modifiez le texte de n’importe quel PDF dans votre navigateur[[, gratuitement]]. Réécrivez dans les polices du document, déplacez des paragraphes. Sans envoi.",
      h1: "Modifier le texte d’un PDF en ligne",
      lead: "Cliquez sur n’importe quel paragraphe et réécrivez-le.",
      cta: "Choisir un PDF à modifier",
      steps: [
        { title: "Ouvrez votre PDF", body: "Sélectionnez-le ou déposez-le n’importe où sur cette page." },
        { title: "Cliquez et tapez", body: "Cliquez sur un paragraphe pour le réécrire ; faites-le glisser pour le déplacer. Changez la police, la taille, la couleur et l’alignement dans le panneau latéral." },
        { title: "Enregistrez", body: "Enregistrer écrit vos modifications dans le fichier sur votre appareil." },
      ],
      about: [
        "Beaucoup d’éditeurs PDF ne vous laissent qu’ajouter du texte par-dessus une page, ou masquer les anciens mots sous un cadre blanc pour écrire dessus. OnePDF change les mots eux-mêmes : cliquez sur un paragraphe et réécrivez-le dans la police que le document utilise déjà, avec sa graisse, son inclinaison, son espacement et son soulignement, pour que la modification ne se voie pas. Faites glisser un paragraphe pour le déplacer.",
        "La police, la taille, la couleur, le gras, l’italique, l’alignement, l’interligne et l’espacement des lettres se changent sur n’importe quel passage, et les caractères absents de la police du document, comme un symbole monétaire ou une autre écriture, sont dessinés avec une police qui les possède, intégrée pour vous. Les pages numérisées deviennent modifiables après l’OCR. Le PDF est modifié sur votre appareil.",
      ],
      features: [
        { title: "Dans les polices du document", body: "Le texte réécrit utilise la police déjà présente dans le PDF, avec sa graisse, son inclinaison, son espacement et son soulignement, pour que la modification ne se voie pas." },
        { title: "Tout ce qu’a un traitement de texte", body: "Police, taille, gras, italique, souligné, couleur, alignement, interligne, espacement des lettres et casse, sur n’importe quel passage." },
        { title: "Toutes les langues", body: "Tapez le symbole du naira, des accents yoruba, de l’arabe ou du hindi : une police qui a ces caractères est trouvée et intégrée pour vous." },
        { title: "Modifiez des documents numérisés", body: "Passez une numérisation à l’OCR et ses mots deviennent du texte modifiable sur la page." },
      ],
      faq: [
        { q: "Puis-je modifier le texte existant d’un PDF, et pas seulement en ajouter ?", a: "Oui. Cliquez sur n’importe quel paragraphe pour le réécrire là où il est, et faites-le glisser pour le déplacer." },
        { q: "Mes modifications seront-elles assorties au reste du document ?", a: "Oui. Les nouveaux mots utilisent la police intégrée du document, avec sa taille, sa graisse, sa couleur et son espacement." },
        { q: "Puis-je modifier un PDF numérisé ?", a: "Oui. Lancez l’OCR depuis la liste des outils ; les mots reconnus se modifient comme n’importe quel autre texte." },
        { q: "Mon PDF est-il envoyé ?", a: upload },
        { q: "Ai-je besoin d’un compte ?", a: "Non. Ouvrez un fichier et commencez à modifier : aucun outil ne demande de compte. Connectez-vous avec un compte TensorActivity si vous voulez que vos fichiers soient conservés pour vous, sur tous les appareils où vous vous connectez." },
      ],
    },
    "add-text-to-pdf": {
      name: "Ajouter du texte à un PDF",
      action: "ajouter du texte à un PDF",
      title: "Ajouter du texte à un PDF[[ gratuit]] – Écrire n’importe où | OnePDF",
      description:
        "Écrivez sur un PDF[[ gratuitement]] : ajoutez du texte n’importe où sur une page, dans la police, la taille et la couleur voulues, puis enregistrez. Sans envoi.",
      h1: "Ajouter du texte à un PDF",
      lead: "Tapez de nouveaux mots n’importe où sur une page : combler un vide, légender un dessin, annoter un formulaire.",
      cta: "Choisir un PDF",
      steps: [
        { title: "Ouvrez votre PDF", body: "Sélectionnez-le ou déposez-le sur cette page." },
        { title: "Tapez vos mots", body: "Tapez-les dans le panneau latéral, puis tracez un cadre sur la page là où ils doivent aller." },
        { title: "Enregistrez", body: "Enregistrer écrit le texte dans le PDF." },
      ],
      about: [
        "Parfois, il faut écrire sur un PDF plutôt que le modifier : remplir un vide dans un formulaire sans champs, légender un dessin, ajouter une date ou une note. Tapez vos mots dans le panneau latéral, tracez un cadre sur la page là où ils doivent aller, et choisissez la police, la taille et la couleur.",
        "Les mots sont ajoutés comme du vrai texte : ils sont recherchables et copiables, et vous pouvez cliquer dessus plus tard pour les réécrire, les remettre en forme ou les déplacer. Cela fonctionne aussi sur les pages numérisées, où le texte se place par-dessus la numérisation.",
      ],
      features: [
        { title: "Du vrai texte, pas une image", body: "Les mots ajoutés peuvent être recherchés, copiés et modifiés plus tard." },
        { title: "Le style de votre choix", body: "Choisissez la police, la taille et la couleur, et changez-les à tout moment." },
        { title: "Tous les caractères", body: "Symboles monétaires, accents et autres écritures sont dessinés avec une police qui les possède." },
      ],
      faq: [
        { q: "Puis-je changer le texte après l’avoir ajouté ?", a: "Oui. Cliquez dessus pour le réécrire ou le remettre en forme, ou faites-le glisser ailleurs." },
        { q: "Puis-je écrire sur un document numérisé ?", a: "Oui. Le texte ajouté se place par-dessus la numérisation, comme sur n’importe quelle page." },
        { q: "Mon PDF est-il envoyé ?", a: upload },
      ],
    },
    "annotate-pdf": {
      name: "Annoter un PDF",
      action: "surligner et commenter un PDF",
      title: "Annoter un PDF[[ gratuit]] – Surligner, commenter, dessiner | OnePDF",
      description:
        "Surlignez, soulignez et commentez un PDF[[ gratuitement]]. Ajoutez notes, formes, flèches, tampons et dessins visibles dans tous les lecteurs PDF. Sans envoi.",
      h1: "Surligner et commenter un PDF",
      lead: "Annotez un PDF comme sur papier : surlignages, notes, flèches et tampons, sous forme d’annotations standard que tout lecteur affiche.",
      cta: "Choisir un PDF",
      steps: [
        { title: "Ouvrez votre PDF", body: "Sélectionnez-le ou déposez-le ici." },
        { title: "Annotez-le", body: "Faites glisser sur des mots pour les surligner, ou choisissez une note, une forme, une flèche ou un stylo." },
        { title: "Enregistrez", body: "Vos annotations sont enregistrées comme annotations standard." },
      ],
      about: [
        "Surlignages, soulignements, barrés, notes, zones de texte, formes, flèches, tracés à main levée et tampons comme APPROUVÉ, PAYÉ et BROUILLON sont enregistrés comme annotations PDF standard. Ils s’affichent dans Adobe Reader, les navigateurs, Aperçu et tous les autres lecteurs PDF, séparés du contenu de la page.",
        "La page Tous les commentaires liste chaque commentaire et chaque annotation du fichier : un document relu peut être traité note par note.",
      ],
      features: [
        { title: "Annotations de texte", body: "Surlignez, soulignez, barrez ou ondulez des mots, dans n’importe quelle couleur." },
        { title: "Notes et zones de texte", body: "Épinglez un commentaire à un endroit, ou écrivez dans un cadre sur la page." },
        { title: "Formes, flèches et tracés", body: "Rectangles, cercles, lignes, flèches, polygones et dessin à main levée." },
        { title: "Tampons", body: "APPROUVÉ, PAYÉ, BROUILLON et d’autres, à la taille du cadre que vous tracez." },
      ],
      faq: [
        { q: "Les autres verront-ils mes surlignages et commentaires ?", a: "Oui. Ce sont des annotations PDF standard, affichées par Adobe Reader, les navigateurs, Aperçu et tous les autres lecteurs." },
        { q: "Puis-je voir tous les commentaires au même endroit ?", a: "Oui. La page Tous les commentaires liste chaque commentaire et chaque annotation du fichier." },
        { q: "Mon PDF est-il envoyé ?", a: upload },
      ],
    },
    "add-image-to-pdf": {
      name: "Ajouter une image à un PDF",
      action: "ajouter une image à un PDF",
      title: "Ajouter une image à un PDF[[ gratuit]] – Insérer JPG ou PNG | OnePDF",
      description:
        "Insérez une image dans un PDF[[ gratuitement]] : un logo, une photo ou une signature numérisée, placée et dimensionnée là où vous la tracez. Sans envoi.",
      h1: "Ajouter une image à un PDF",
      lead: "Placez un logo, une photo ou une signature numérisée sur n’importe quelle page, à la taille et à l’endroit voulus.",
      cta: "Choisir un PDF",
      steps: [
        { title: "Ouvrez votre PDF", body: "Sélectionnez-le ou déposez-le sur cette page." },
        { title: "Placez l’image", body: "Choisissez un JPG ou un PNG dans le panneau latéral et tracez un cadre sur la page." },
        { title: "Enregistrez", body: "L’image est enregistrée dans le PDF." },
      ],
      about: [
        "Ajoutez un logo à un papier à en-tête, une photo à un rapport ou une signature numérisée à un contrat. Choisissez un JPG ou un PNG, tracez un cadre sur la page et l’image s’y ajuste sans être déformée ; un PNG transparent se pose sur la page sans carré blanc autour.",
        "Les images ajoutées peuvent encore être déplacées, redimensionnées et supprimées ensuite. Pour la même image sur chaque page, discrète et en diagonale, utilisez plutôt Filigrane PDF.",
      ],
      features: [
        { title: "Proportions conservées", body: "L’image s’ajuste au cadre que vous tracez sans être étirée." },
        { title: "PNG transparents", body: "Logos et signatures sur fond transparent se posent proprement sur la page." },
        { title: "Déplacez et redimensionnez ensuite", body: "Les images ajoutées peuvent être déplacées, redimensionnées et supprimées plus tard." },
      ],
      faq: [
        { q: "Quels formats d’image puis-je ajouter ?", a: "JPG et PNG, y compris les PNG transparents." },
        { q: "Mon PDF est-il envoyé ?", a: upload },
      ],
    },
    "fill-pdf-form": {
      name: "Remplir un formulaire PDF",
      action: "remplir un formulaire PDF",
      title: "Remplir un formulaire PDF en ligne[[ gratuit]] | OnePDF",
      description:
        "Remplissez des formulaires PDF[[ gratuitement]] : saisissez du texte, cochez des cases, choisissez des options, puis enregistrez ou aplatissez. Sans envoi.",
      h1: "Remplir un formulaire PDF",
      lead: "Saisissez dans les champs d’un formulaire, cochez ses cases et choisissez ses options.",
      cta: "Choisir un formulaire",
      steps: [
        { title: "Ouvrez votre formulaire", body: "Sélectionnez le formulaire PDF ou déposez-le ici." },
        { title: "Remplissez les champs", body: "Chaque champ est listé dans le panneau latéral : saisissez, cochez ou choisissez." },
        { title: "Enregistrez ou aplatissez", body: "Enregistrez le formulaire rempli, ou aplatissez-le dans la page pour l’envoyer." },
      ],
      about: [
        "Beaucoup de formulaires PDF ont des champs intégrés : zones de texte, cases à cocher, boutons radio et listes déroulantes. OnePDF liste chaque champ dans le panneau latéral : un long formulaire se remplit de haut en bas sans chercher la case suivante, et les réponses sont enregistrées dans les champs mêmes du formulaire.",
        "Une fois terminé, aplatissez le formulaire pour intégrer les réponses à la page, afin que personne ne puisse les modifier. Un formulaire qui n’est qu’une page imprimée avec des lignes se remplit avec Ajouter du texte et se signe avec Signer un PDF.",
      ],
      features: [
        { title: "Les champs du formulaire", body: "Champs de texte, cases à cocher, boutons radio et listes déroulantes sont remplis comme le formulaire les définit." },
        { title: "Pas de champs ? Écrivez quand même", body: "Pour un formulaire qui n’est qu’une page imprimée, utilisez Ajouter du texte pour écrire sur les lignes." },
        { title: "Aplatissez une fois fini", body: "Intégrez les réponses à la page pour que personne ne puisse les modifier." },
      ],
      faq: [
        { q: "Et si mon formulaire PDF n’a pas de champs à remplir ?", a: "Utilisez Ajouter du texte pour écrire n’importe où sur la page, et Signer pour ajouter votre signature." },
        { q: "Puis-je aussi signer le formulaire ?", a: "Oui. Dessinez votre signature, placez une image de signature, ou signez avec un certificat depuis la page Signer." },
        { q: "Mon formulaire est-il envoyé ?", a: upload },
      ],
    },
    "sign-pdf": {
      name: "Signer un PDF",
      action: "signer un PDF",
      title: "Signer un PDF[[ gratuit]] – À la main ou numériquement | OnePDF",
      description:
        "Signez un PDF[[ gratuitement]] : dessinez votre signature, ajoutez-en une image, ou signez et certifiez avec un certificat numérique. Privé, sans envoi.",
      h1: "Signer un PDF",
      lead: "Dessinez votre signature sur la page, ou signez avec un certificat pour que chacun puisse vérifier que le document n’a pas changé depuis.",
      cta: "Choisir un PDF à signer",
      steps: [
        { title: "Ouvrez votre PDF", body: "Sélectionnez le document ou déposez-le sur cette page." },
        { title: "Signez-le", body: "Dessinez au stylo, placez une image de votre signature ou choisissez un certificat." },
        { title: "Enregistrez", body: "Enregistrez le PDF signé sur votre appareil." },
      ],
      about: [
        "Il y a deux façons de signer un PDF. Une signature dessinée est une image de votre écriture sur la page : dessinez-la, ou placez-en une image. Une signature numérique est cryptographique : elle enregistre qui a signé, avec un certificat, et les lecteurs PDF peuvent vérifier que rien n’a changé depuis.",
        "Utilisez un certificat délivré à votre nom, ou créez-en un auto-signé sur la page Signer. Votre certificat et son mot de passe sont utilisés sur votre appareil et ne sont jamais envoyés, connecté ou non.",
      ],
      features: [
        { title: "Dessinez-la", body: "Signez avec la souris, le pavé tactile ou le doigt, dans n’importe quelle couleur." },
        { title: "Signatures numériques", body: "Signez ou certifiez avec votre propre certificat .p12 ou .pfx, ou créez-en un ici." },
        { title: "Vérifiez les signatures", body: "Voyez si les signatures déjà présentes sur un document sont intactes, et qui l’a signé." },
      ],
      faq: [
        { q: "Quelle différence entre une signature dessinée et une signature numérique ?", a: "Une signature dessinée est une image de votre écriture sur la page. Une signature numérique est cryptographique : les lecteurs PDF peuvent vérifier qui a signé et si quelque chose a changé ensuite." },
        { q: "Ai-je besoin d’un certificat pour signer ?", a: "Seulement pour une signature numérique. Vous pouvez utiliser un certificat délivré à votre nom, ou en créer un auto-signé sur la page Signer. Dessiner une signature ne demande rien." },
        { q: "Mon PDF ou mon certificat sont-ils envoyés ?", a: `${upload} Votre certificat et son mot de passe ne sont jamais envoyés, connecté ou non.` },
      ],
    },
    "redact-pdf": {
      name: "Caviarder un PDF",
      action: "caviarder un PDF",
      title: "Caviarder un PDF[[ gratuit]] – Supprimer du texte pour de bon | OnePDF",
      description:
        "Caviardez un PDF[[ gratuitement]] : masquez texte et images et supprimez pour de bon ce qui est dessous, impossible à copier ou rechercher. Sans envoi.",
      h1: "Caviarder un PDF",
      lead: "Masquez des noms, des numéros et des images.",
      cta: "Choisir un PDF",
      steps: [
        { title: "Ouvrez votre PDF", body: "Sélectionnez-le ou déposez-le sur cette page." },
        { title: "Marquez ce qu’il faut supprimer", body: "Tracez des cadres sur le texte et les images à caviarder." },
        { title: "Appliquez et enregistrez", body: "Appliquer supprime le contenu et réécrit le fichier pour qu’il n’en reste aucune copie." },
      ],
      about: [
        "Un rectangle noir dessiné sur du texte le cache à l’écran, mais les mots restent souvent dans le fichier, où n’importe qui peut les sélectionner, les copier ou les rechercher. Un vrai caviardage les supprime. OnePDF efface de la page le texte et les images sous chaque cadre, puis reconstruit le fichier pour qu’aucune version antérieure ne les conserve.",
        "Chaque zone marquée est listée avant l’application : vous pouvez les revoir et en retirer. Le caviardage se fait sur votre appareil ; pour une confidentialité maximale, caviardez sans être connecté, afin que l’original non caviardé ne soit jamais enregistré dans un compte.",
      ],
      features: [
        { title: "Vraiment supprimé", body: "Les mots sous un caviardage sont effacés de la page : impossible de les sélectionner, de les copier ou de les rechercher." },
        { title: "Aucune copie cachée", body: "Le fichier est réécrit après le caviardage : le texte d’origine ne reste pas dans une version antérieure." },
        { title: "Vérifiez avant d’appliquer", body: "Chaque zone marquée est listée ; retirez-en avant d’appliquer." },
      ],
      faq: [
        { q: "Le texte caviardé disparaît-il vraiment ?", a: "Oui. Le texte et les images sous chaque cadre sont effacés de la page, et le fichier est reconstruit pour qu’aucune version antérieure ne les conserve." },
        { q: "Puis-je annuler un caviardage ?", a: "Avant de l’appliquer, oui : les marques peuvent être retirées de la liste. Une fois appliqué et enregistré, le contenu disparaît pour de bon." },
        { q: "Mon PDF est-il envoyé ?", a: `${upload} C’est d’autant plus important pour un document à caviarder : connecté, le fichier est enregistré dans votre compte dès son ouverture, non caviardé, et remplacé par le fichier caviardé à l’enregistrement. Pour garder l’original hors de votre compte, caviardez sans être connecté, ou choisissez « Conserver sur cet appareil uniquement » pour ce fichier.` },
      ],
    },
    "watermark-pdf": {
      name: "Filigrane PDF",
      action: "ajouter un filigrane à un PDF",
      title: "Ajouter un filigrane à un PDF[[ gratuit]] – Texte ou logo | OnePDF",
      description:
        "Ajoutez un filigrane à un PDF[[ gratuitement]] : CONFIDENTIEL, BROUILLON ou votre logo sur chaque page, à l’angle et l’opacité voulus. Sans envoi.",
      h1: "Ajouter un filigrane à un PDF",
      lead: "Apposez du texte ou un logo sur les pages : discret, en diagonale, sur toutes les pages ou celles de votre choix.",
      cta: "Choisir un PDF",
      steps: [
        { title: "Ouvrez votre PDF", body: "Sélectionnez-le ou déposez-le ici." },
        { title: "Réglez le filigrane", body: "Tapez le texte ou choisissez une image, puis réglez la taille, la couleur, l’angle et l’opacité." },
        { title: "Appliquez et enregistrez", body: "Le filigrane est ajouté aux pages ; enregistrez pour le conserver." },
      ],
      about: [
        "Marquez un document CONFIDENTIEL ou BROUILLON, ou placez votre logo sur chaque page. Tapez le texte ou choisissez un PNG ou un JPG, puis réglez la taille, la couleur, l’angle et l’opacité : en diagonale et discret, ou droit et marqué.",
        "Appliquez-le à toutes les pages ou à une plage de pages. Un filigrane ajouté avec OnePDF peut être retiré avec OnePDF, avant ou après l’enregistrement.",
      ],
      features: [
        { title: "Texte ou image", body: "Des mots comme CONFIDENTIEL ou BROUILLON, ou votre logo en PNG ou JPG." },
        { title: "L’angle et l’opacité de votre choix", body: "En diagonale, droit ou entre les deux, aussi discret ou marqué que vous le souhaitez." },
        { title: "Toutes les pages ou certaines", body: "Filigranez tout le document ou une plage de pages." },
      ],
      faq: [
        { q: "Puis-je utiliser mon logo comme filigrane ?", a: "Oui. Choisissez un PNG ou un JPG ; les PNG transparents donnent le meilleur résultat." },
        { q: "Puis-je retirer un filigrane plus tard ?", a: "Un filigrane ajouté ici peut être retiré avec OnePDF, avant ou après l’enregistrement." },
        { q: "Mon PDF est-il envoyé ?", a: upload },
      ],
    },
    "add-page-numbers-to-pdf": {
      name: "Numéroter les pages",
      action: "numéroter les pages d’un PDF",
      title: "Numéroter les pages d’un PDF[[ gratuit]] | OnePDF",
      description:
        "Numérotez les pages d’un PDF[[ gratuitement]] : choisissez l’emplacement, le premier numéro et un préfixe comme « Page ». En-têtes et pieds aussi. Sans envoi.",
      h1: "Ajouter des numéros de page à un PDF",
      lead: "Numérotez chaque page : en bas au centre, en haut à droite ou où vous voulez, à partir de n’importe quel numéro.",
      cta: "Choisir un PDF",
      steps: [
        { title: "Ouvrez votre PDF", body: "Sélectionnez-le ou déposez-le sur cette page." },
        { title: "Choisissez le style", body: "Position, premier numéro, préfixe et taille, ou une ligne d’en-tête et de pied de page." },
        { title: "Appliquez et enregistrez", body: "Les numéros sont ajoutés ; enregistrez pour les conserver." },
      ],
      about: [
        "Numérotez les pages en haut ou en bas, à gauche, au centre ou à droite, à partir de n’importe quel numéro, complété de zéros comme 001 si vous le souhaitez, avec un mot comme « Page » devant le numéro.",
        "Choisissez les pages à numéroter, pour qu’une couverture reste sans numéro, et ajoutez en même temps une ligne d’en-tête ou de pied de page sur chaque page. Numéroter après une fusion donne une seule suite à ce qui était des fichiers séparés.",
      ],
      features: [
        { title: "Six positions", body: "En haut ou en bas ; à gauche, au centre ou à droite." },
        { title: "Votre propre format", body: "Commencez à n’importe quel numéro, complétez en 001 et ajoutez des mots comme « Page » devant." },
        { title: "En-têtes et pieds de page", body: "Ajoutez aussi une ligne de texte en haut ou en bas de chaque page." },
      ],
      faq: [
        { q: "Puis-je commencer la numérotation à un autre numéro que 1 ?", a: "Oui. Indiquez le premier numéro et choisissez les pages à numéroter." },
        { q: "Mon PDF est-il envoyé ?", a: upload },
      ],
    },
    "merge-pdf": {
      name: "Fusionner des PDF",
      action: "fusionner des fichiers PDF",
      title: "Fusionner des PDF[[ gratuit]] – Combiner des PDF rapidement | OnePDF",
      description:
        "Fusionnez des fichiers PDF en un seul[[ gratuitement]]. Classez-les dans l’ordre voulu et combinez-les en quelques secondes, dans votre navigateur, sans envoi.",
      h1: "Fusionner des fichiers PDF",
      lead: "Combinez plusieurs PDF en un seul document, dans l’ordre de votre choix.",
      cta: "Choisir des fichiers PDF",
      steps: [
        { title: "Choisissez vos PDF", body: "Sélectionnez au moins deux fichiers à la fois, ou déposez-les sur cette page." },
        { title: "Classez-les", body: "Le premier s’ouvre ; les autres attendent dans la liste Fusionner, où vous pouvez les réordonner." },
        { title: "Fusionnez et enregistrez", body: "Cliquez sur Fusionner, puis enregistrez le PDF combiné." },
      ],
      about: [
        "La fusion se fait sur votre ordinateur : pas d’envoi à attendre, et pas d’autre limite au nombre de fichiers que la mémoire de votre appareil. Choisissez les PDF ensemble : le premier s’ouvre, les autres attendent dans la liste Fusionner, où vous pouvez les classer avant de cliquer sur Fusionner.",
        "Le premier fichier est conservé tel quel et les pages des autres sont ajoutées à la suite, quel que soit leur format. Avant d’enregistrer, vous pouvez encore réorganiser, faire pivoter ou supprimer des pages du document fusionné, numéroter ses pages ou le compresser.",
      ],
      features: [
        { title: "Autant de fichiers que vous voulez", body: "Fusionnez autant de PDF que vous le souhaitez, quel que soit leur format de page." },
        { title: "Le premier fichier intact", body: "Le premier PDF est conservé tel quel, et les pages des autres fichiers sont ajoutées à la suite." },
        { title: "Modifiez le résultat", body: "Réorganisez, supprimez ou faites pivoter des pages du PDF fusionné avant de l’enregistrer." },
      ],
      faq: [
        { q: "Y a-t-il une limite au nombre de PDF à fusionner ?", a: "Pas de limite fixe, seulement la mémoire de votre appareil. La fusion se fait sur votre ordinateur, pas sur un serveur." },
        { q: "Puis-je changer l’ordre ?", a: "Oui. Montez et descendez les fichiers dans la liste Fusionner avant la fusion, et les pages dans le panneau Pages ensuite." },
        { q: "Mes fichiers sont-ils envoyés ?", a: upload },
      ],
    },
    "split-pdf": {
      name: "Diviser un PDF",
      action: "diviser un PDF",
      title: "Diviser un PDF[[ gratuit]] – Séparer les pages en fichiers | OnePDF",
      description:
        "Divisez un PDF en fichiers séparés[[ gratuitement]] : chaque page à part, ou des plages comme 1-3, 4-9. Dans votre navigateur, sans envoi.",
      h1: "Diviser un PDF",
      lead: "Découpez un PDF en fichiers plus petits : un par page, ou les plages de pages que vous saisissez.",
      cta: "Choisir un PDF",
      steps: [
        { title: "Ouvrez votre PDF", body: "Sélectionnez-le ou déposez-le sur cette page." },
        { title: "Choisissez comment diviser", body: "Chaque page dans son propre fichier, ou des plages comme 1-3, 5, 8-10." },
        { title: "Enregistrez les fichiers", body: "Choisissez un dossier : chaque partie est enregistrée dans son propre PDF." },
      ],
      about: [
        "Divisez un long PDF en un fichier par page, ou selon les plages que vous saisissez, comme 1-3, 5, 8-10. Chaque partie est enregistrée dans son propre PDF dans le dossier de votre choix, numérotée dans l’ordre, et l’original ne change pas.",
        "C’est le moyen le plus rapide d’envoyer un seul chapitre, de séparer des documents numérisés passés ensemble ou d’extraire les pages que quelqu’un doit signer.",
      ],
      features: [
        { title: "Par page ou par plage", body: "Un fichier par page, ou exactement les plages que vous saisissez." },
        { title: "Directement dans un dossier", body: "Toutes les parties vont dans le dossier de votre choix, numérotées dans l’ordre." },
        { title: "Original intact", body: "La division écrit de nouveaux fichiers ; votre PDF ne change pas." },
      ],
      faq: [
        { q: "Comment extraire seulement quelques pages ?", a: "Saisissez une plage comme 2-4 et enregistrez-la, ou utilisez Extraire des pages." },
        { q: "Mon PDF est-il envoyé ?", a: upload },
      ],
    },
    "compress-pdf": {
      name: "Compresser un PDF",
      action: "compresser un PDF",
      title: "Compresser un PDF[[ gratuit]] – Réduire la taille d’un PDF | OnePDF",
      description:
        "Compressez un PDF[[ gratuitement]] pour pouvoir l’envoyer par e-mail. Trois niveaux, le texte reste net. Rien n’est envoyé : tout se passe sur votre appareil.",
      h1: "Compresser un PDF",
      lead: "Allégez un PDF pour l’e-mail et le web en choisissant la force de compression des images, tandis que le texte reste net.",
      cta: "Choisir un PDF",
      steps: [
        { title: "Ouvrez votre PDF", body: "Sélectionnez-le ou déposez-le sur cette page. Sa taille actuelle s’affiche." },
        { title: "Choisissez un niveau", body: "Léger garde les images en taille réelle ; Équilibré les réduit ; Le plus léger vise l’e-mail." },
        { title: "Compressez et enregistrez", body: "Voyez le gain de taille, puis téléchargez ou enregistrez." },
      ],
      about: [
        "L’essentiel du poids d’un gros PDF vient en général de ses images : numérisations, photos et images collées en pleine résolution d’appareil photo. OnePDF les réduit et les recompresse, réduit les polices intégrées aux lettres utilisées par le document et supprime les images répétées et les objets inutilisés. Le texte et les dessins vectoriels ne sont jamais touchés : ils restent nets à tous les niveaux.",
        "Léger garde les images en taille réelle, Équilibré les réduit et Le plus léger produit un fichier pour l’e-mail et le web. Vous voyez le gain avant d’enregistrer, et si un niveau ne réduit pas le fichier, celui-ci reste exactement tel qu’il était.",
      ],
      features: [
        { title: "Le texte reste net", body: "Seules les images sont réduites et recompressées ; le texte et les dessins ne sont pas touchés." },
        { title: "Polices allégées", body: "Les polices intégrées sont réduites aux lettres utilisées par le document." },
        { title: "Doublons supprimés", body: "Les images répétées et les objets inutilisés sont retirés du fichier." },
      ],
      faq: [
        { q: "La compression réduit-elle la qualité ?", a: "Le texte et les dessins vectoriels gardent toute leur qualité à chaque niveau. Les images sont davantage réduites et recompressées avec Équilibré et Le plus léger." },
        { q: "Et si le fichier ne diminue pas ?", a: "Si un niveau ne le rend pas plus léger, le fichier reste exactement tel qu’il était, et vous pouvez essayer un niveau plus fort." },
        { q: "Mon PDF est-il envoyé ?", a: upload },
      ],
    },
    "rotate-pdf": {
      name: "Faire pivoter un PDF",
      action: "faire pivoter les pages d’un PDF",
      title: "Faire pivoter un PDF[[ gratuit]] – Tourner des pages | OnePDF",
      description:
        "Faites pivoter les pages d’un PDF[[ gratuitement]] : tournez une page ou tout le document de 90° et enregistrez-le ainsi. Dans votre navigateur, sans envoi.",
      h1: "Faire pivoter les pages d’un PDF",
      lead: "Remettez à l’endroit les pages de travers ou à l’envers : une à une ou toutes ensemble, et enregistrez-les ainsi.",
      cta: "Choisir un PDF",
      steps: [
        { title: "Ouvrez votre PDF", body: "Sélectionnez-le ou déposez-le sur cette page." },
        { title: "Tournez les pages", body: "Dans le panneau Pages, faites pivoter vers la gauche ou la droite la page affichée." },
        { title: "Enregistrez", body: "Les pages restent tournées où que le PDF soit ouvert." },
      ],
      about: [
        "Les pages numérisées sortent souvent de travers ou à l’envers. Faites-les pivoter dans le panneau Pages, une à une : la rotation est écrite dans le fichier, donc chaque page est à l’endroit dans tous les lecteurs, pas seulement sur votre écran.",
        "Annuler fonctionne aussi pour les rotations. Le même panneau réorganise, copie et supprime des pages : une numérisation se remet en ordre en une seule fois.",
      ],
      features: [
        { title: "Enregistré dans le fichier", body: "La rotation est écrite dans le PDF, pas seulement dans votre affichage." },
        { title: "Page par page", body: "Ne faites pivoter que les pages qui en ont besoin." },
        { title: "Annuler", body: "Changé d’avis ? Annuler fonctionne aussi pour les rotations." },
      ],
      faq: [
        { q: "La rotation restera-t-elle quand j’enverrai le PDF ?", a: "Oui. Elle est enregistrée dans le fichier : tous les lecteurs affichent la page tournée." },
        { q: "Mon PDF est-il envoyé ?", a: upload },
      ],
    },
    "delete-pdf-pages": {
      name: "Supprimer des pages PDF",
      action: "supprimer des pages d’un PDF",
      title: "Supprimer des pages d’un PDF[[ gratuit]] | OnePDF",
      description:
        "Supprimez des pages d’un PDF[[ gratuitement]] : retirez les pages blanches, en trop ou privées et gardez le reste. Dans votre navigateur ; rien n’est envoyé.",
      h1: "Supprimer des pages d’un PDF",
      lead: "Retirez les pages inutiles et gardez le reste.",
      cta: "Choisir un PDF",
      steps: [
        { title: "Ouvrez votre PDF", body: "Sélectionnez-le ou déposez-le sur cette page." },
        { title: "Supprimez des pages", body: "Allez à une page et supprimez-la dans le panneau Pages." },
        { title: "Enregistrez", body: "Enregistrez le PDF sans ces pages." },
      ],
      about: [
        "Retirez les pages blanches d’une numérisation, la page de garde ajoutée par quelqu’un ou les pages contenant des informations que vous ne voulez pas envoyer. Parcourez le document et supprimez des pages dans le panneau Pages ; Annuler récupère la mauvaise jusqu’à l’enregistrement.",
        "Pour ne garder que quelques pages d’un long document, Extraire des pages est plus rapide : saisissez les plages voulues et enregistrez-les dans un nouveau fichier.",
      ],
      features: [
        { title: "Page par page", body: "Parcourez le document et supprimez exactement les pages choisies." },
        { title: "Annuler", body: "Supprimé la mauvaise page ? Annuler la récupère." },
        { title: "Ou n’en garder que certaines", body: "Pour ne conserver que quelques pages, utilisez Extraire des pages." },
      ],
      faq: [
        { q: "Puis-je récupérer une page supprimée ?", a: "Oui, avec Annuler, jusqu’à l’enregistrement. Après, rouvrez le fichier d’origine." },
        { q: "Mon PDF est-il envoyé ?", a: upload },
      ],
    },
    "organize-pdf": {
      name: "Organiser un PDF",
      action: "organiser les pages d’un PDF",
      title: "Organiser un PDF[[ gratuit]] – Réordonner, ajouter, copier | OnePDF",
      description:
        "Organisez un PDF[[ gratuitement]] : réordonnez les pages, ajoutez des pages blanches, dupliquez, faites pivoter, supprimez, puis enregistrez. Sans envoi.",
      h1: "Organiser les pages d’un PDF",
      lead: "Mettez les pages dans le bon ordre, ajoutez des pages blanches, copiez, tournez et supprimez : tout au même endroit.",
      cta: "Choisir un PDF",
      steps: [
        { title: "Ouvrez votre PDF", body: "Sélectionnez-le ou déposez-le sur cette page." },
        { title: "Réorganisez", body: "Avancez ou reculez la page affichée, copiez-la, ajoutez une page blanche, faites-la pivoter ou supprimez-la." },
        { title: "Enregistrez", body: "Enregistrez le PDF réorganisé." },
      ],
      about: [
        "Le panneau Pages sert à mettre un PDF en ordre : avancer ou reculer une page, insérer des pages blanches, dupliquer une page, la faire pivoter ou la supprimer, avec annulation à chaque étape.",
        "Pour intégrer des pages d’autres PDF, fusionnez-les d’abord, puis organisez toutes les pages ici. Le résultat est enregistré en un seul PDF sur votre appareil.",
      ],
      features: [
        { title: "Réordonner", body: "Avancez ou reculez n’importe quelle page dans le document." },
        { title: "Ajouter et dupliquer", body: "Insérez des pages blanches et copiez les pages existantes." },
        { title: "Tous les outils de pages réunis", body: "Faites pivoter et supprimez depuis le même panneau, avec annulation à chaque étape." },
      ],
      faq: [
        { q: "Puis-je combiner des pages d’autres PDF ?", a: "Oui. Utilisez Fusionner des PDF pour ajouter d’autres fichiers, puis réordonnez leurs pages ici." },
        { q: "Mon PDF est-il envoyé ?", a: upload },
      ],
    },
    "extract-pdf-pages": {
      name: "Extraire des pages PDF",
      action: "extraire des pages d’un PDF",
      title: "Extraire des pages d’un PDF[[ gratuit]] | OnePDF",
      description:
        "Extrayez des pages d’un PDF dans un nouveau fichier[[ gratuitement]] : saisissez des plages comme 2-5, 9 et enregistrez-les seules. Privé : rien n’est envoyé.",
      h1: "Extraire des pages d’un PDF",
      lead: "Enregistrez seulement les pages utiles dans un nouveau PDF, en laissant l’original tel quel.",
      cta: "Choisir un PDF",
      steps: [
        { title: "Ouvrez votre PDF", body: "Sélectionnez-le ou déposez-le sur cette page." },
        { title: "Saisissez les pages", body: "Indiquez des plages comme 2-5, 9 dans le panneau Diviser." },
        { title: "Enregistrez le nouveau PDF", body: "Les pages choisies sont enregistrées dans leur propre fichier." },
      ],
      about: [
        "Saisissez les pages dont vous avez besoin, en pages isolées et en plages du type 2-5, 9 : elles sont enregistrées dans un nouveau PDF. Plusieurs plages donnent plusieurs fichiers d’un coup, et l’original garde toutes ses pages.",
        "Extraire et Diviser sont le même outil : Diviser peut aussi enregistrer chaque page dans son propre fichier.",
      ],
      features: [
        { title: "Plages exactes", body: "Pages isolées et plages, dans n’importe quelle combinaison." },
        { title: "Original inchangé", body: "Un nouveau fichier est écrit ; votre PDF garde toutes ses pages." },
        { title: "Plusieurs à la fois", body: "Plusieurs plages donnent plusieurs fichiers en une seule fois." },
      ],
      faq: [
        { q: "Quelle différence entre Extraire et Diviser ?", a: "C’est le même outil : Extraire enregistre les plages que vous saisissez, Diviser peut aussi enregistrer chaque page dans son propre fichier." },
        { q: "Mon PDF est-il envoyé ?", a: upload },
      ],
    },
    "protect-pdf": {
      name: "Protéger un PDF",
      action: "protéger un PDF par mot de passe",
      title: "Protéger un PDF par mot de passe[[ gratuit]] – Chiffrer un PDF | OnePDF",
      description:
        "Protégez un PDF par mot de passe[[ gratuitement]] : chiffrez-le pour qu’il ne s’ouvre qu’avec votre mot de passe. Fait sur votre appareil, sans envoi.",
      h1: "Protéger un PDF par mot de passe",
      lead: "Verrouillez un PDF avec un mot de passe, pour que seules les personnes à qui vous le donnez puissent l’ouvrir.",
      cta: "Choisir un PDF",
      steps: [
        { title: "Ouvrez votre PDF", body: "Sélectionnez-le ou déposez-le sur cette page." },
        { title: "Définissez un mot de passe", body: "Saisissez-le deux fois dans le panneau Mot de passe." },
        { title: "Enregistrez", body: "Le PDF enregistré demande le mot de passe avant de s’ouvrir." },
      ],
      about: [
        "Un mot de passe défini ici chiffre le contenu du fichier : le PDF ne peut s’ouvrir dans aucun lecteur sans lui. Ce n’est pas un simple indicateur qu’un lecteur pourrait ignorer.",
        "Le mot de passe et le fichier restent sur votre appareil. Conservez le mot de passe précieusement : il ne peut pas être récupéré, et c’est ce qui fait sa sécurité. Pour le changer ou le retirer plus tard, ouvrez le PDF avec le mot de passe et utilisez le panneau Mot de passe.",
      ],
      features: [
        { title: "Chiffré, pas seulement signalé", body: "Le contenu du fichier est chiffré avec votre mot de passe." },
        { title: "Changez-le ou retirez-le ensuite", body: "Ouvrez-le avec le mot de passe pour en définir un nouveau ou le retirer." },
        { title: "Privé par conception", body: "Le mot de passe et le fichier ne quittent jamais votre appareil." },
      ],
      faq: [
        { q: "Et si j’oublie le mot de passe ?", a: "Il ne peut pas être récupéré ; c’est ce qui fait sa sécurité. Conservez-le en lieu sûr." },
        { q: "Puis-je retirer le mot de passe plus tard ?", a: "Oui. Ouvrez le PDF avec son mot de passe et retirez-le dans le panneau Mot de passe ; voir Déverrouiller un PDF." },
        { q: "Mon PDF ou mon mot de passe sont-ils envoyés ?", a: upload },
      ],
    },
    "unlock-pdf": {
      name: "Déverrouiller un PDF",
      action: "retirer le mot de passe d’un PDF",
      title: "Déverrouiller un PDF[[ gratuit]] – Retirer un mot de passe | OnePDF",
      description:
        "Retirez le mot de passe d’un PDF que vous pouvez ouvrir[[, gratuitement]] : saisissez-le une fois et enregistrez une copie sans lui. Sans envoi.",
      h1: "Retirer le mot de passe d’un PDF",
      lead: "Ouvrez le PDF une fois avec son mot de passe et enregistrez une copie sans.",
      cta: "Choisir un PDF verrouillé",
      steps: [
        { title: "Ouvrez votre PDF", body: "Sélectionnez-le, puis saisissez son mot de passe quand il est demandé." },
        { title: "Retirez le mot de passe", body: "Dans le panneau Mot de passe, retirez-le." },
        { title: "Enregistrez", body: "La copie enregistrée s’ouvre sans mot de passe." },
      ],
      about: [
        "Saisir un mot de passe à chaque ouverture de votre propre relevé ou bulletin de salaire finit par lasser. Ouvrez le PDF une fois avec son mot de passe, retirez-le dans le panneau Mot de passe et enregistrez une copie qui s’ouvre sans. Les pages, le texte, les formulaires et les signets restent tels quels.",
        "OnePDF ne casse pas les mots de passe : vous devez le connaître. Le mot de passe est utilisé sur votre appareil et n’est jamais envoyé nulle part.",
      ],
      features: [
        { title: "Pour les fichiers que vous pouvez ouvrir", body: "Il vous faut le mot de passe une fois ; OnePDF ne casse pas les mots de passe." },
        { title: "Rien d’autre ne change", body: "Les pages, le texte, les formulaires et les signets restent tels quels." },
        { title: "Sur votre appareil", body: "Le mot de passe n’est jamais envoyé nulle part." },
      ],
      faq: [
        { q: "OnePDF peut-il déverrouiller un PDF sans le mot de passe ?", a: "Non. Il faut connaître le mot de passe pour ouvrir le fichier ; OnePDF enregistre ensuite une copie sans lui." },
        { q: "Mon PDF ou mon mot de passe sont-ils envoyés ?", a: upload },
      ],
    },
    "ocr-pdf": {
      name: "OCR PDF",
      action: "passer un PDF numérisé à l’OCR",
      title: "OCR PDF[[ gratuit]] – Rendre modifiables les PDF numérisés | OnePDF",
      description:
        "Passez un PDF numérisé à l’OCR[[ gratuitement]] : reconnaissez ses mots pour les chercher, les copier et les modifier. Une cinquantaine de langues, sur votre appareil.",
      h1: "Passer un PDF numérisé à l’OCR",
      lead: "Reconnaissez les mots des pages numérisées et des photos de documents.",
      cta: "Choisir un PDF numérisé",
      steps: [
        { title: "Ouvrez votre numérisation", body: "Choisissez le PDF, ou une photo, qui devient un PDF." },
        { title: "Reconnaissez", body: "Cliquez sur Reconnaître ; les mots sont lus sur votre appareil, avec sa puce graphique quand c’est possible." },
        { title: "Modifiez ou convertissez", body: "Cliquez sur n’importe quel mot pour le modifier, ou convertissez le document en Word, Excel ou texte." },
      ],
      about: [
        "Une page numérisée est une image de texte : on ne peut ni la chercher, ni la copier, ni la modifier. L’OCR, la reconnaissance optique de caractères, trouve les mots dans l’image et les ajoute à la page sous forme de texte. OnePDF exécute les modèles de reconnaissance de PaddleOCR dans votre navigateur, sur votre propre appareil, dans une cinquantaine de langues, dont l’anglais, le chinois, le japonais, le français, l’espagnol, l’allemand et le portugais.",
        "Une fois reconnus, les mots peuvent être recherchés et copiés, modifiés comme tout autre texte, et convertis avec PDF en Word, Excel ou texte. Les photos de documents fonctionnent aussi : une image s’ouvre d’abord en PDF.",
      ],
      features: [
        { title: "Reconnaissance moderne", body: "Les modèles PP-OCRv6 de PaddleOCR, qui lisent l’anglais, la plupart des langues européennes, le chinois et le japonais." },
        { title: "Modifiez la numérisation elle-même", body: "Les mots reconnus peuvent être réécrits directement sur la page numérisée, en gardant le papier derrière." },
        { title: "Privé", body: "La reconnaissance fonctionne dans votre navigateur ; la numérisation n’est jamais envoyée à un service d’OCR." },
      ],
      faq: [
        { q: "Quelles langues l’OCR prend-il en charge ?", a: "Une cinquantaine : anglais, chinois, japonais et des dizaines de langues à écriture latine comme le français, l’espagnol, l’allemand et le portugais. Les modèles adaptés aux langues de votre navigateur sont choisis pour vous. Les lettres à point souscrit, comme en yoruba, ne sont pas encore reconnues." },
        { q: "L’OCR fonctionne-t-il sur un serveur ?", a: "Non. Les modèles de reconnaissance fonctionnent dans votre navigateur, sur votre propre appareil : la reconnaissance de texte n’utilise jamais de serveur, connecté ou non." },
        { q: "Puis-je convertir une numérisation en Word après l’OCR ?", a: "Oui. Une fois les mots reconnus, PDF en Word, Excel et texte les utilisent." },
      ],
    },
  },
};
