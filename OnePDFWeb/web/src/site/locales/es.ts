/**
 * What the Spanish pages say: the home page, every tool's page and the FAQ
 * (pages.ts, `SiteText`). The same claims as the English pages, no more:
 * each is something the engine does. `[[…]]` is price wording (site.ts,
 * `priced`). Tú, as the app speaks.
 */

import type { SiteText } from "../pages";

/** "Is my file uploaded?", the same words for every tool, as in English (pages.ts, `uploadAnswer`). */
const upload =
  "Solo si inicias sesión. Sin iniciar sesión, OnePDF abre tu archivo dentro de tu navegador, en tu propio dispositivo, y no se sube a ningún servidor. Si inicias sesión con una cuenta de TensorActivity, los archivos que abres también se guardan en tu cuenta, cifrados, para que los tengas en todos los dispositivos donde inicies sesión.";

export const text: SiteText = {
  home: {
    title: "OnePDF – Editor y conversor de PDF[[ gratis]], sin subir archivos",
    description:
      "Edita, convierte, une, comprime, firma y aplica OCR a PDF[[ gratis]] en tu navegador. De PDF a Word, Excel y PowerPoint y viceversa, sin subir archivos.",
    h1: "Editor y conversor de PDF[[ gratis]] que funciona en tu dispositivo",
    lead: "Edita el texto de un PDF, conviértelo a Word, Excel y PowerPoint y desde ellos, une, divide, comprime, firma, censura y reconoce escaneos. Todo funciona en tu navegador, en tu propio ordenador o móvil, sin instalar nada ni registrarte.",
    reasons: [
      {
        title: "Tus archivos se quedan contigo",
        body: "El motor de OnePDF funciona dentro de tu navegador, así que el PDF se abre, se edita y se guarda en tu propio dispositivo. Sin iniciar sesión, no se sube nada a ningún servidor: ideal para contratos, extractos bancarios, informes médicos y todo lo que no darías a una web.",
      },
      {
        title: "Edita el texto que ya está ahí",
        body: "Haz clic en un párrafo para reescribirlo con la fuente, el tamaño y el color del propio documento, o arrástralo a otro sitio de la página. Cambian las palabras de verdad, no se pega un recuadro blanco encima.",
      },
      {
        title: "Conversiones que siguen siendo editables",
        body: "PDF a Word da párrafos de verdad, PDF a Excel da números reales en filas y columnas, y PDF a PowerPoint da cuadros de texto que puedes mover. Word, Excel, PowerPoint, imágenes y texto se convierten en PDF con la misma facilidad.",
      },
      {
        title: "Los escaneos se vuelven texto",
        body: "El reconocimiento de texto en unos 50 idiomas también funciona en tu dispositivo, así que una página escaneada o fotografiada se convierte en texto que puedes buscar, copiar, editar y convertir.",
      },
      {
        title: "Una censura que elimina de verdad",
        body: "Censurar borra del archivo las palabras y las imágenes que quedan bajo cada recuadro y lo reconstruye, así que lo que tapaste no se puede copiar, buscar ni recuperar de una versión anterior.",
      },
      {
        title: "Funciona en todas partes y no añade nada",
        body: "Cualquier navegador moderno en Windows, Mac, Linux, ChromeOS, Android o iPhone. No se añade ninguna marca de agua a tus archivos y, una vez cargado, OnePDF vuelve a abrirse sin conexión.",
      },
    ],
  },
  categories: {
    "Convert from PDF": "Convertir desde PDF",
    "Convert to PDF": "Convertir a PDF",
    "Edit & sign": "Editar y firmar",
    Organize: "Organizar",
    "Security & scans": "Seguridad y escaneos",
  },
  faq: {
    name: "Preguntas frecuentes",
    title: "Preguntas frecuentes sobre OnePDF | OnePDF",
    description:
      "Respuestas sobre OnePDF y cada una de sus herramientas: subida de archivos y privacidad, editar el texto de un PDF, convertir, unir, comprimir, firmar y OCR.",
    h1: "Preguntas frecuentes",
    about: "Sobre OnePDF",
    free: {
      q: "¿OnePDF es gratis?",
      a: "Sí. Todas las herramientas de esta web funcionan en tu navegador sin cuenta ni registro, y no se cobra nada.",
    },
    general: [
      {
        q: "¿Se suben mis archivos a un servidor?",
        a: "No. OnePDF funciona dentro de tu navegador, así que tus archivos se abren, se editan y se convierten en tu propio dispositivo. Se guarda una copia de cada archivo que abres en este navegador para que puedas volver a abrirlo desde Recientes; puedes quitarla cuando quieras.",
      },
      {
        q: "¿Puedo editar el texto que ya tiene un PDF?",
        a: "Sí. Haz clic en cualquier párrafo para reescribirlo con la fuente del propio documento, o arrástralo para moverlo. Para editar una página escaneada, aplica antes el OCR.",
      },
      {
        q: "¿Qué formatos puede convertir OnePDF?",
        a: "PDF a Word (.docx), Excel (.xlsx), PowerPoint (.pptx), JPG, PNG, texto sin formato y Markdown, y Word, Excel (.xlsx, .xls, .ods), PowerPoint, JPG, PNG, texto y Markdown a PDF.",
      },
    ],
  },
  tools: {
    "pdf-to-word": {
      name: "PDF a Word",
      action: "convertir un PDF a Word",
      title: "PDF a Word[[ gratis]] – Convierte a DOCX editable | OnePDF",
      description:
        "Convierte un PDF en un documento de Word editable[[ gratis]]. Conserva fuentes, tamaños, colores y diseño, y pone en tablas el texto en columnas. Sin subir archivos.",
      h1: "Convertir PDF a Word",
      lead: "Convierte un PDF en un .docx que puedes editar en Word, Google Docs o LibreOffice.",
      cta: "Elegir un PDF",
      steps: [
        { title: "Elige tu PDF", body: "Selecciónalo o suéltalo en cualquier parte de esta página. Se abre en tu navegador." },
        { title: "Convierte a Word", body: "Word ya está seleccionado en el panel Convertir. Pulsa Convertir." },
        { title: "Guarda el .docx", body: "El archivo de Word se guarda en tu dispositivo, listo para abrir y editar." },
      ],
      about: [
        "Un PDF no recuerda cómo se escribió. Solo registra dónde se dibujó cada trozo de texto en la página: no hay párrafos, ni columnas, ni estilos. Para darte un documento de Word con el que trabajar, OnePDF vuelve a convertir esas posiciones en párrafos, detecta la fuente, el tamaño y el color de cada fragmento de texto y escribe cada página como una sección de un .docx del mismo tamaño que la página.",
        "La conversión se hace dentro de tu navegador, así que contratos, currículums y extractos se convierten sin enviarse a ningún sitio. Una página escaneada no tiene texto que leer hasta que se reconoce: aplica antes el OCR y sus palabras se convertirán como cualquier otro texto.",
      ],
      features: [
        { title: "Se conserva el formato", body: "Cada párrafo mantiene su fuente, tamaño, color, negrita, cursiva, subrayado y alineación, y queda donde estaba en la página." },
        { title: "Una sección por página", body: "Cada página pasa a ser una sección de Word con su propio tamaño, así que las páginas A4, Carta y apaisadas se mantienen como eran." },
        { title: "Columnas y tablas, una al lado de otra", body: "El texto que estaba en paralelo (dos columnas, celdas de tabla, una etiqueta junto a su valor) va a una tabla sin bordes, así que sigue siendo editable." },
        { title: "También escaneos", body: "Aplica primero el OCR a un PDF escaneado y sus palabras reconocidas se convierten en texto editable de verdad." },
      ],
      faq: [
        { q: "¿El archivo de Word es editable?", a: "Sí. El texto sale como párrafos de Word de verdad, no como imágenes de texto, así que puedes reescribirlo, cambiar su estilo y redistribuirlo." },
        { q: "¿Quedará exactamente igual que el PDF?", a: "Muy parecido. Un PDF registra dónde se dibujó cada línea, no cómo se construyó el documento, así que el diseño se reconstruye a partir de la página. Word sustituye las fuentes que no tienes por otras parecidas, y las líneas y formas dibujadas se omiten; el conversor te avisa cuando omite algo." },
        { q: "¿Puedo convertir a Word un PDF escaneado?", a: "Sí. Ábrelo, aplica el OCR desde la lista de herramientas para reconocer sus palabras y después conviértelo. Sin OCR, una página escaneada se convierte en una imagen." },
        { q: "¿Se sube mi PDF?", a: upload },
        { q: "¿Funciona con Google Docs y LibreOffice?", a: "Sí. El resultado es un archivo .docx estándar, que abren Word, Google Docs, Pages y LibreOffice." },
      ],
    },
    "pdf-to-excel": {
      name: "PDF a Excel",
      action: "convertir un PDF a Excel",
      title: "PDF a Excel[[ gratis]] – Tablas a XLSX | OnePDF",
      description:
        "Convierte las tablas de un PDF en una hoja de Excel[[ gratis]]. Las palabras van a filas y columnas y los números siguen siendo números que puedes sumar. Sin subir nada.",
      h1: "Convertir PDF a Excel",
      lead: "Saca las tablas de un PDF y pásalas a un libro .xlsx: cada página, una hoja; cada número, un número de verdad.",
      cta: "Elegir un PDF",
      steps: [
        { title: "Elige tu PDF", body: "Un extracto, una factura, un informe con tablas: selecciónalo o suéltalo aquí." },
        { title: "Convierte a Excel", body: "Excel está seleccionado en el panel Convertir. Pulsa Convertir." },
        { title: "Abre el libro", body: "Cada página es su propia hoja, con las palabras en las filas y columnas donde estaban." },
      ],
      about: [
        "Una tabla en un PDF son solo palabras colocadas en cuadrícula; el archivo no sabe que forman una tabla. OnePDF mira dónde está cada palabra, convierte los huecos verticales de la página en columnas y las líneas en filas, y escribe cada página en su propia hoja de un libro .xlsx.",
        "Cantidades como 1.234,50, (12) y 45 % se convierten en números reales con el formato de la página, así que puedes sumarlos y ordenarlos al momento, mientras que códigos como 007 siguen siendo texto. Extractos bancarios y facturas se quedan en tu dispositivo todo el tiempo: no se sube nada para convertirlos.",
      ],
      features: [
        { title: "Filas y columnas de la página", body: "Las palabras se colocan en filas según la línea en la que están y en columnas según su posición en la página, así que una tabla se lee como una tabla." },
        { title: "Números que se pueden sumar", body: "1.234,50, (12) y 45 % se convierten en los números que son, con el formato de la página, así que las fórmulas funcionan enseguida." },
        { title: "Se conservan los encabezados en negrita", body: "El texto en negrita en la página queda en negrita en su celda." },
      ],
      faq: [
        { q: "¿Detecta las tablas automáticamente?", a: "Sí. Mira dónde está cada palabra: los huecos verticales de la página se convierten en columnas y las líneas en filas. El texto fuera de las tablas también se incluye, una línea por fila." },
        { q: "¿Los números se convierten en números de verdad?", a: "Sí, cuando se leen como números. Un código con un cero delante, como 007, se queda como texto para no cambiarlo, y una cantidad con símbolo de moneda se queda tal cual." },
        { q: "¿Puede convertir un extracto bancario escaneado?", a: "Aplica primero el OCR para que se reconozcan las palabras y después conviértelo a Excel." },
        { q: "¿Se sube mi PDF?", a: upload },
      ],
    },
    "pdf-to-powerpoint": {
      name: "PDF a PowerPoint",
      action: "convertir un PDF a PowerPoint",
      title: "PDF a PowerPoint[[ gratis]] – Diapositivas PPTX editables | OnePDF",
      description:
        "Convierte un PDF a PowerPoint[[ gratis]]: cada página, una diapositiva con cuadros de texto, imágenes y formas editables donde estaban. Privado: no se sube nada.",
      h1: "Convertir PDF a PowerPoint",
      lead: "Convierte cada página del PDF en una diapositiva de PowerPoint cuyo texto, imágenes y recuadros puedes seguir moviendo y editando.",
      cta: "Elegir un PDF",
      steps: [
        { title: "Elige tu PDF", body: "Una presentación que te enviaron en PDF, un folleto, un póster: selecciónalo o suéltalo." },
        { title: "Convierte a PowerPoint", body: "PowerPoint está seleccionado en el panel Convertir. Pulsa Convertir." },
        { title: "Edita tus diapositivas", body: "Abre el .pptx en PowerPoint, Keynote o Google Slides y cambia lo que quieras." },
      ],
      about: [
        "Alguien te envía una presentación en PDF y necesitas cambiar una diapositiva. OnePDF reconstruye cada página como una diapositiva de PowerPoint: cada párrafo se convierte en un cuadro de texto con su fuente, tamaño y color, las fotos y logotipos se pasan como las imágenes originales, y los rectángulos rellenos y las líneas rectas se convierten en formas que puedes recolorear.",
        "Las curvas y los dibujos a mano alzada se omiten, y el conversor te lo dice, en lugar de convertir toda la diapositiva en una imagen. Abre el .pptx en PowerPoint, Keynote o Google Slides y edítalo como siempre.",
      ],
      features: [
        { title: "Cuadros de texto donde estaba el texto", body: "Cada párrafo se convierte en un cuadro de texto en su sitio de la diapositiva, con su fuente, tamaño y color." },
        { title: "Las imágenes siguen siendo imágenes", body: "Las fotos y los logotipos se pasan como las imágenes originales, no como capturas de la página." },
        { title: "Recuadros y líneas como formas", body: "Los rectángulos rellenos y las líneas rectas se convierten en formas de PowerPoint que puedes recolorear y redimensionar." },
      ],
      faq: [
        { q: "¿Puedo editar las diapositivas?", a: "Sí. El texto está en cuadros de texto de verdad y las imágenes son imágenes de verdad, así que todo se puede mover, cambiar de estilo y reescribir." },
        { q: "¿Qué pasa con las páginas de distintos tamaños?", a: "Una presentación tiene un solo tamaño de diapositiva, así que las páginas de otro tamaño se escalan para encajar y se centran. El conversor te avisa cuando lo hace." },
        { q: "¿Se conservan los dibujos curvos?", a: "Los rectángulos y las líneas rectas, sí. Las curvas y los dibujos a mano alzada se omiten, y el conversor te avisa cuando lo hace." },
        { q: "¿Se sube mi PDF?", a: upload },
      ],
    },
    "pdf-to-jpg": {
      name: "PDF a JPG",
      action: "convertir un PDF a JPG",
      title: "PDF a JPG[[ gratis]] – Guarda páginas como imágenes | OnePDF",
      description:
        "Convierte las páginas de un PDF en imágenes JPG[[ gratis]], una por página a 144 ppp. Funciona en tu navegador; tu PDF nunca se sube a ningún sitio.",
      h1: "Convertir PDF a JPG",
      lead: "Guarda las páginas de un PDF como imágenes JPG: todas, o solo la que necesitas.",
      cta: "Elegir un PDF",
      steps: [
        { title: "Elige tu PDF", body: "Selecciona el archivo o suéltalo en esta página." },
        { title: "Elige las páginas", body: "Todas, o solo la que ves en pantalla. JPG ya está seleccionado." },
        { title: "Guarda las imágenes", body: "Elige una carpeta y cada página se guarda como su propio .jpg." },
      ],
      about: [
        "Cada página se dibuja a 144 puntos por pulgada, el doble del tamaño con el que se ve en pantalla al 100 %, y se guarda como JPG: una página A4 sale de unos 1190 × 1684 píxeles. Es lo bastante nítido para presentaciones, documentos y mensajes, y lo bastante ligero para enviarlo.",
        "Guarda todas las páginas en una carpeta, numeradas en orden, o solo la página que estás viendo. Para texto, gráficos y dibujos de líneas que deben quedar perfectamente nítidos, elige PNG en el mismo panel.",
      ],
      features: [
        { title: "Nítido a 144 ppp", body: "El doble de la resolución de pantalla: claro en móviles y documentos, y ligero para enviar." },
        { title: "Todas las páginas o una", body: "Guarda un documento entero en una carpeta, o solo la página que estás viendo." },
        { title: "¿Necesitas transparencia o un texto más nítido?", body: "Elige PNG en el mismo panel: sin pérdida, y mejor para texto y diagramas." },
      ],
      faq: [
        { q: "¿Qué resolución tienen las imágenes?", a: "144 puntos por pulgada, así que una página A4 sale de unos 1190 × 1684 píxeles." },
        { q: "¿JPG o PNG?", a: "JPG da archivos más pequeños y va bien para fotos y escaneos. PNG no pierde calidad y mantiene el texto y los dibujos perfectamente nítidos. Los dos están en el panel Convertir." },
        { q: "¿Se sube mi PDF?", a: upload },
      ],
    },
    "pdf-to-png": {
      name: "PDF a PNG",
      action: "convertir un PDF a PNG",
      title: "PDF a PNG[[ gratis]] – Imágenes nítidas sin pérdida | OnePDF",
      description:
        "Convierte las páginas de un PDF en imágenes PNG sin pérdida[[ gratis]]. El texto y los dibujos siguen nítidos. Funciona en tu navegador: tu PDF nunca se sube.",
      h1: "Convertir PDF a PNG",
      lead: "Guarda páginas de un PDF como imágenes PNG sin pérdida: la mejor opción para texto, gráficos y diagramas.",
      cta: "Elegir un PDF",
      steps: [
        { title: "Elige tu PDF", body: "Selecciónalo o suéltalo en cualquier parte de esta página." },
        { title: "Elige las páginas", body: "Todas, o la que ves en pantalla. PNG ya está seleccionado." },
        { title: "Guarda las imágenes", body: "Cada página se guarda como su propio archivo .png." },
      ],
      about: [
        "PNG no tiene pérdida: letras, líneas y colores planos salen exactamente como se dibujaron, sin el emborronado que añade la compresión JPG en los bordes. Por eso es el formato adecuado para páginas de texto, gráficos, diagramas y capturas que vas a poner en una presentación, una wiki o una herramienta de diseño.",
        "Las páginas se dibujan a 144 puntos por pulgada y se guardan como un archivo por página en la carpeta que elijas. OnePDF lee y dibuja tu PDF en tu navegador, así que nunca se sube.",
      ],
      features: [
        { title: "Sin pérdida", body: "Ningún artefacto de compresión alrededor de letras o líneas, por mucho que acerques la imagen." },
        { title: "Pensado para presentaciones y documentos", body: "Pon una página directamente en una presentación, una wiki o una herramienta de diseño." },
        { title: "Todo el documento de una vez", body: "Guarda todas las páginas en la carpeta que elijas, numeradas en orden." },
      ],
      faq: [
        { q: "¿Por qué PNG en lugar de JPG?", a: "PNG mantiene el texto, los gráficos y los dibujos de líneas perfectamente nítidos. Los archivos JPG son más pequeños y mejores para fotografías." },
        { q: "¿De qué tamaño son las imágenes?", a: "Las páginas se dibujan a 144 puntos por pulgada, el doble del tamaño con el que se ven en pantalla al 100 %." },
        { q: "¿Se sube mi PDF?", a: upload },
      ],
    },
    "pdf-to-text": {
      name: "PDF a texto",
      action: "convertir un PDF a texto o Markdown",
      title: "PDF a texto[[ gratis]] – Extrae texto o Markdown | OnePDF",
      description:
        "Extrae el texto de un PDF como texto sin formato o Markdown[[ gratis]], en orden de lectura y con columnas. Los escaneos funcionan tras el OCR. Sin subir nada.",
      h1: "Convertir PDF a texto o Markdown",
      lead: "Saca las palabras de un PDF en el orden en que se leen: como texto sin formato, o como Markdown con sus títulos y listas.",
      cta: "Elegir un PDF",
      steps: [
        { title: "Elige tu PDF", body: "Selecciónalo o suéltalo en esta página." },
        { title: "Texto o Markdown", body: "Texto sin formato está seleccionado; cambia a Markdown para conservar títulos, negritas, listas y tablas." },
        { title: "Guarda el archivo", body: "Se guarda un archivo .txt o .md en tu dispositivo." },
      ],
      about: [
        "Al copiar texto de un PDF a menudo salen mezcladas las líneas de dos columnas, porque un PDF guarda el texto en el orden en que se dibujó, no en el que se lee. OnePDF calcula primero el orden de lectura: las columnas, de una en una, y los bloques en paralelo, juntos.",
        "Guárdalo como texto sin formato, o como Markdown que conserva los títulos (detectados por el texto más grande que el cuerpo), la negrita, la cursiva, las listas y las tablas sencillas. Es una forma rápida de pasar un documento a una app de notas, una wiki o un prompt.",
      ],
      features: [
        { title: "Orden de lectura, no de dibujo", body: "Las columnas se leen de una en una y los bloques en paralelo se mantienen juntos, así que los párrafos no se mezclan." },
        { title: "Markdown que conserva la estructura", body: "Los títulos salen del texto más grande que el cuerpo, y se conservan negritas, cursivas, listas y tablas sencillas." },
        { title: "También páginas escaneadas", body: "Aplica antes el OCR y se incluirán las palabras reconocidas." },
      ],
      faq: [
        { q: "¿Funciona con PDF escaneados?", a: "Sí, una vez reconocido el escaneo con OCR. Sin OCR, una página escaneada no tiene texto que extraer, y el conversor te dice qué páginas son." },
        { q: "¿Qué conserva el Markdown?", a: "Títulos, negrita y cursiva, listas con viñetas y numeradas, y el texto en paralelo como tablas. Las fuentes, los colores y las posiciones no forman parte de Markdown." },
        { q: "¿Se sube mi PDF?", a: upload },
      ],
    },
    "word-to-pdf": {
      name: "Word a PDF",
      action: "convertir un Word a PDF",
      title: "Word a PDF[[ gratis]] – Convierte DOCX a PDF | OnePDF",
      description:
        "Convierte documentos de Word a PDF[[ gratis]]: títulos, listas, tablas, imágenes y tamaños de página, en cualquier idioma. En tu navegador, sin subir archivos.",
      h1: "Convertir Word a PDF",
      lead: "Convierte un .docx en un PDF que se ve igual en cualquier dispositivo, con sus estilos, listas, tablas e imágenes.",
      cta: "Elegir un archivo de Word",
      steps: [
        { title: "Elige tu .docx", body: "Selecciona el documento de Word o suéltalo aquí." },
        { title: "Se convierte en PDF", body: "El documento se compone página a página y se abre como un PDF que puedes revisar." },
        { title: "Guárdalo", body: "Pulsa Guardar para quedarte con el PDF, o edítalo antes con cualquier herramienta." },
      ],
      about: [
        "OnePDF compone un .docx página a página en tu navegador siguiendo los estilos del propio documento: títulos, fuentes, tamaños, colores, viñetas y numeración, tablas con celdas combinadas y sombreado, e imágenes donde estaban. El texto de cualquier escritura se compone correctamente, incluidos el árabe, el hebreo, el hindi y el chino.",
        "Si una fuente del documento no está en tu dispositivo, se usa la más parecida del mismo tipo y se te dice cuál. Los encabezados y pies de página aún no se incluyen, y el conversor te avisa cuando un documento los tiene. El PDF se abre en el editor, así que puedes revisarlo, firmarlo o unirlo con otros archivos antes de guardarlo.",
      ],
      features: [
        { title: "Estilos y listas", body: "Títulos, fuentes, tamaños, colores, viñetas y listas numeradas siguen los estilos del propio documento." },
        { title: "Tablas e imágenes", body: "Las tablas conservan sus columnas, celdas combinadas y sombreado; las imágenes JPEG y PNG quedan donde estaban." },
        { title: "Cualquier escritura", body: "Árabe, hebreo, hindi, chino, yoruba: el texto en cualquier idioma se compone y se dibuja correctamente." },
      ],
      faq: [
        { q: "¿Qué archivos de Word puedo convertir?", a: "Cualquier .docx, el formato que Word usa desde 2007. Para un .doc antiguo, ábrelo en Word, guárdalo como .docx y conviértelo." },
        { q: "¿Se conservarán mis fuentes?", a: "Se usan las fuentes de tu documento cuando este dispositivo las tiene. Si no, se usa la más parecida del mismo tipo (con serifa, sin serifa o monoespaciada), y el conversor te dice qué fuentes se sustituyeron." },
        { q: "¿Se incluyen los encabezados y pies de página?", a: "Todavía no. Se incluyen el texto, las tablas, las listas y las imágenes; el conversor te avisa cuando un documento tiene encabezados o pies que ha omitido." },
        { q: "¿Se sube mi documento?", a: upload },
      ],
    },
    "excel-to-pdf": {
      name: "Excel a PDF",
      action: "convertir un Excel a PDF",
      title: "Excel a PDF[[ gratis]] – Convierte XLSX a PDF | OnePDF",
      description:
        "Convierte hojas de cálculo de Excel a PDF[[ gratis]]: .xlsx, .xls y .ods. Cada hoja, impresa como una cuadrícula limpia que cabe en la página. Sin subir nada.",
      h1: "Convertir Excel a PDF",
      lead: "Imprime un libro en PDF: cada hoja como una cuadrícula ordenada, girada o ajustada a la página cuando es ancha.",
      cta: "Elegir una hoja de cálculo",
      steps: [
        { title: "Elige tu hoja de cálculo", body: "Un archivo .xlsx, .xlsm, .xls u OpenDocument .ods." },
        { title: "Se convierte en PDF", body: "Cada hoja se imprime por turno, con su nombre arriba cuando hay varias." },
        { title: "Guárdalo", body: "Pulsa Guardar para quedarte con el PDF." },
      ],
      about: [
        "Una hoja de cálculo rara vez cabe sola en una página. OnePDF imprime cada hoja como una cuadrícula limpia, pone en horizontal las hojas anchas o las ajusta, y continúa las muy anchas en la página siguiente. Los números se alinean a la derecha y el texto a la izquierda, y el texto largo se extiende a las celdas vacías de al lado, como en Excel.",
        "Lee .xlsx, .xlsm y .xlsb, el antiguo .xls y el .ods de OpenDocument de LibreOffice. Los valores se muestran como en el formato General de Excel, con las fechas como año-mes-día; los colores de celda, los bordes y los gráficos aún no se incluyen, y el conversor te lo dice.",
      ],
      features: [
        { title: "Cabe en la página", body: "Las hojas anchas se ponen en horizontal o se reducen para caber; las muy anchas continúan sus columnas en la página siguiente." },
        { title: "Se lee como Excel", body: "Números a la derecha, texto a la izquierda y el texto largo extendiéndose a las celdas vacías de al lado, como lo muestra Excel." },
        { title: "Formatos antiguos y abiertos", body: "Los .xls de Excel 97–2003 y los .ods de LibreOffice se convierten igual que los .xlsx." },
      ],
      faq: [
        { q: "¿Qué formatos de hoja de cálculo funcionan?", a: ".xlsx, .xlsm, .xlsb, el antiguo .xls y el .ods de OpenDocument." },
        { q: "¿Se conservan los colores de celda y los formatos de número?", a: "Los valores se muestran como en el formato General de Excel, y las fechas como año-mes-día. Los colores de celda, los bordes, las fuentes y los gráficos aún no se incluyen, y el conversor lo indica." },
        { q: "¿Se sube mi hoja de cálculo?", a: upload },
      ],
    },
    "powerpoint-to-pdf": {
      name: "PowerPoint a PDF",
      action: "convertir un PowerPoint a PDF",
      title: "PowerPoint a PDF[[ gratis]] – Diapositivas PPTX a PDF | OnePDF",
      description:
        "Convierte presentaciones de PowerPoint a PDF[[ gratis]]: una página por diapositiva con su tema, diseño, texto e imágenes. Privado, sin subir archivos.",
      h1: "Convertir PowerPoint a PDF",
      lead: "Comparte una presentación como un PDF que cualquiera puede abrir: una página por diapositiva, con los colores del tema, las fuentes, las viñetas y las imágenes.",
      cta: "Elegir una presentación",
      steps: [
        { title: "Elige tu .pptx", body: "Selecciona la presentación o suéltala en esta página." },
        { title: "Se convierte en PDF", body: "Cada diapositiva visible se convierte en una página del tamaño de la diapositiva." },
        { title: "Guárdalo", body: "Pulsa Guardar para quedarte con el PDF, o únelo antes con otros archivos." },
      ],
      about: [
        "Un PDF se abre igual en cualquier dispositivo, por eso es la forma segura de enviar diapositivas. OnePDF dibuja cada diapositiva visible como una página del tamaño de la diapositiva, con los colores del tema, las fuentes, los marcadores de posición, las viñetas, los fondos y las imágenes que vienen de la diapositiva, su diseño y su patrón, como los dibuja PowerPoint.",
        "Los rectángulos, los recuadros redondeados, las elipses, las flechas, las líneas y las tablas conservan sus rellenos y contornos. Las diapositivas ocultas se omiten, como cuando PowerPoint imprime. Los gráficos y SmartArt aún no se dibujan, y el conversor te dice cuántos se omitieron.",
      ],
      features: [
        { title: "Temas y diseños", body: "Los marcadores de posición, estilos de texto, viñetas, colores de fondo e imágenes vienen de la diapositiva, su diseño y su patrón, como los dibuja PowerPoint." },
        { title: "Formas y tablas", body: "Rectángulos, recuadros redondeados, elipses, flechas, líneas y tablas se dibujan con sus rellenos y contornos." },
        { title: "Se omiten las diapositivas ocultas", body: "Las diapositivas que ocultaste se dejan fuera, como hace PowerPoint al imprimir." },
      ],
      faq: [
        { q: "¿Se incluyen las animaciones o las notas del orador?", a: "No. Un PDF no tiene animaciones, y las notas del orador no se imprimen en las diapositivas." },
        { q: "¿Se convierten los gráficos?", a: "Todavía no. Los gráficos y los diagramas SmartArt se omiten, y el conversor te dice cuántos." },
        { q: "¿Se sube mi presentación?", a: upload },
      ],
    },
    "jpg-to-pdf": {
      name: "JPG a PDF",
      action: "convertir JPG a PDF",
      title: "JPG a PDF[[ gratis]] – Convierte fotos en un PDF | OnePDF",
      description:
        "Convierte fotos JPG en un PDF[[ gratis]]. Varias imágenes se convierten en un solo PDF, una por página y bien orientadas. Nada sale de tu dispositivo.",
      h1: "Convertir JPG a PDF",
      lead: "Pon fotos, escaneos y capturas en un solo PDF: una página por imagen, cada una bien orientada.",
      cta: "Elegir imágenes",
      steps: [
        { title: "Elige tus imágenes", body: "Selecciona uno o varios archivos JPG o PNG, o suéltalos aquí." },
        { title: "Se convierten en PDF", body: "Cada imagen es una página, con su tamaño y orientada como se sostenía la cámara." },
        { title: "Guárdalo", body: "Pulsa Guardar, o antes edítalo, reordénalo o comprímelo." },
      ],
      about: [
        "Fotografías un recibo, un formulario firmado o una pizarra y tienes un JPG, cuando lo que te pidieron era un PDF. Elige una imagen o varias y cada una será una página de un mismo PDF, con su tamaño y orientada como se sostenía la cámara, no como la guardó el sensor.",
        "Antes de guardar puedes reordenar las páginas, añadir texto, comprimir el archivo para el correo o aplicar OCR para que las palabras de las fotos se puedan buscar y copiar. Tu navegador lee las fotos y nunca se suben.",
      ],
      features: [
        { title: "Bien orientadas", body: "Las fotos del móvil hechas de lado se giran como se hicieron, no como las guardó el sensor." },
        { title: "Muchas imágenes, un PDF", body: "Elige las que quieras; cada una será su propia página, en el orden elegido." },
        { title: "Edítalo antes de guardar", body: "Añade texto, reordena páginas, aplica OCR a un documento fotografiado o comprímelo para enviarlo por correo." },
      ],
      faq: [
        { q: "¿Puedo combinar varias imágenes en un solo PDF?", a: "Sí. Selecciónalas todas a la vez y cada una será una página del mismo PDF." },
        { q: "¿Puedo hacer que se puedan buscar las palabras de una foto?", a: "Sí. Después de convertir, aplica el OCR desde la lista de herramientas para reconocer el texto." },
        { q: "¿Se suben mis fotos?", a: upload },
      ],
    },
    "png-to-pdf": {
      name: "PNG a PDF",
      action: "convertir PNG a PDF",
      title: "PNG a PDF[[ gratis]] – Convierte imágenes en PDF | OnePDF",
      description:
        "Convierte imágenes PNG a PDF[[ gratis]], con su transparencia. Combina varias en un solo documento. Funciona en tu navegador, sin subir nada.",
      h1: "Convertir PNG a PDF",
      lead: "Crea un PDF con capturas, diagramas y otras imágenes PNG: una página por imagen, píxel a píxel.",
      cta: "Elegir imágenes",
      steps: [
        { title: "Elige tus imágenes", body: "Selecciona uno o varios archivos PNG (o JPG)." },
        { title: "Se convierten en PDF", body: "Cada imagen es una página de su mismo tamaño." },
        { title: "Guárdalo", body: "Pulsa Guardar para quedarte con el PDF." },
      ],
      about: [
        "Las imágenes PNG entran en el PDF píxel a píxel: no se recomprime nada, así que las capturas y los diagramas siguen exactamente igual de nítidos, y las zonas transparentes siguen transparentes en la página.",
        "Elige varias imágenes, PNG y JPG juntas, y cada una será una página de su propio tamaño en un solo documento. Si el resultado pesa más de lo que necesitas, Comprimir PDF puede reducirlo después.",
      ],
      features: [
        { title: "Sin pérdida", body: "Los píxeles PNG se incrustan tal cual, sin recomprimir." },
        { title: "Se conserva la transparencia", body: "Las zonas transparentes siguen transparentes en la página." },
        { title: "De capturas a documentos", body: "Convierte una serie de capturas en un PDF para enviar o imprimir." },
      ],
      faq: [
        { q: "¿Se reduce la calidad de las imágenes?", a: "No. Las imágenes PNG se incrustan sin recomprimir. Usa Comprimir después si quieres un archivo más pequeño." },
        { q: "¿Puedo mezclar PNG y JPG?", a: "Sí. Elige los dos tipos juntos y cada uno será una página." },
        { q: "¿Se suben mis imágenes?", a: upload },
      ],
    },
    "text-to-pdf": {
      name: "Texto a PDF",
      action: "convertir texto o Markdown a PDF",
      title: "Texto a PDF[[ gratis]] – TXT y Markdown a PDF | OnePDF",
      description:
        "Convierte un archivo .txt o Markdown a PDF[[ gratis]]. Los títulos, negritas, cursivas y listas de Markdown se componen como deben. Sin subir nada.",
      h1: "Convertir texto o Markdown a PDF",
      lead: "Convierte un archivo de texto sin formato o Markdown en un PDF limpio y paginado.",
      cta: "Elegir un archivo de texto",
      steps: [
        { title: "Elige tu archivo", body: "Un archivo .txt, .md o .markdown." },
        { title: "Se convierte en PDF", body: "Se componen los títulos, el énfasis y las listas de Markdown; el texto sin formato conserva sus líneas." },
        { title: "Guárdalo", body: "Pulsa Guardar para quedarte con el PDF." },
      ],
      about: [
        "Un archivo .txt conserva sus líneas tal cual, en páginas limpias con márgenes regulares que se cortan donde deben. Un archivo Markdown se compone: los títulos se convierten en títulos, el énfasis en negrita y cursiva, y las listas en listas, en lugar de mostrar los símbolos que escribiste.",
        "Cada párrafo del PDF es texto de verdad, así que se puede buscar y copiar, y reescribir o cambiar de estilo después con Editar PDF.",
      ],
      features: [
        { title: "Formato Markdown", body: "Títulos, negrita, cursiva y listas se componen, no se muestran como símbolos." },
        { title: "Páginas que fluyen", body: "Los archivos largos se reparten en páginas con márgenes regulares." },
        { title: "Editable después", body: "Cada párrafo del PDF se puede reescribir o cambiar de estilo después con Editar PDF." },
      ],
      faq: [
        { q: "¿Admite Markdown?", a: "Sí. Se componen los títulos, la negrita, la cursiva y las listas de los archivos .md y .markdown." },
        { q: "¿Se sube mi archivo?", a: upload },
      ],
    },
    "create-pdf": {
      name: "Crear PDF",
      action: "crear un PDF desde cero",
      title: "Crear PDF online[[ gratis]] – Escribe un PDF nuevo | OnePDF",
      description:
        "Escribe un PDF nuevo desde cero en tu navegador[[, gratis]]: títulos, listas, tablas, enlaces e imágenes en páginas A4 o Carta. O empieza con páginas en blanco.",
      h1: "Crear un PDF desde cero",
      lead: "Escribe un documento y conviértelo en PDF, o empieza con páginas en blanco y pon en ellas lo que quieras.",
      cta: "Empezar a escribir",
      steps: [
        { title: "Escribe", body: "Escribe tu documento: títulos, negritas y colores, listas, tablas, enlaces e imágenes, en el tamaño de papel que elijas." },
        { title: "Crea el PDF", body: "Pulsa Crear PDF. Se componen las páginas y el PDF se abre en el editor, donde funcionan todas las demás herramientas." },
        { title: "Guárdalo", body: "Guarda el PDF, o descarga lo que escribiste como documento de Word para seguir editándolo después." },
      ],
      about: [
        "No todos los PDF empiezan siendo otro archivo. Escribe uno aquí como en un procesador de textos: títulos, negritas y colores, listas, tablas, enlaces e imágenes, en papel A4, Carta, Oficio o A5, en vertical u horizontal, con los márgenes que elijas. Pulsa Crear PDF y las páginas se componen en tu navegador.",
        "El PDF se abre en el editor, donde funcionan todas las demás herramientas, y lo que escribiste también se puede descargar como documento de Word para seguir editándolo. O empieza con páginas en blanco y coloca texto, imágenes, formas y firmas donde quieras. Tu borrador se guarda en este navegador mientras escribes, así que recargar la página no lo pierde.",
      ],
      features: [
        { title: "Un documento de verdad, no una imagen", body: "El texto del PDF es texto de verdad: se puede buscar, copiar y volver a editar." },
        { title: "Papel y márgenes", body: "A4, Carta, Oficio o A5, en vertical u horizontal, con los márgenes que quieras." },
        { title: "También páginas en blanco", body: "Empieza con tantas páginas vacías como necesites y añade texto, imágenes, formas y firmas con las herramientas del editor." },
        { title: "También como Word", body: "Lo que escribes se puede descargar como .docx para abrirlo en Word, Google Docs o LibreOffice." },
      ],
      faq: [
        { q: "¿Puedo crear un PDF sin Word?", a: "Sí. Escríbelo aquí y pulsa Crear PDF: OnePDF compone las páginas en tu navegador. No necesitas nada más." },
        { q: "¿Puedo añadir imágenes y tablas?", a: "Sí. Inserta una imagen desde tu dispositivo, o una tabla con las filas y columnas que necesites. Ambas se conservan en el PDF." },
        { q: "¿Puedo empezar con un PDF en blanco?", a: "Sí. Elige Páginas en blanco, cuántas y de qué tamaño, y el PDF vacío se abre en el editor para que añadas texto, imágenes, formas o una firma." },
        { q: "¿Se sube lo que escribo?", a: upload },
      ],
    },
    "edit-pdf": {
      name: "Editar PDF",
      action: "editar el texto de un PDF",
      title: "Editar PDF online[[ gratis]] – Cambia el texto de un PDF | OnePDF",
      description:
        "Edita el texto de cualquier PDF en tu navegador[[, gratis]]. Reescribe con las fuentes del documento, mueve párrafos, añade texto e imágenes. Sin subir nada.",
      h1: "Editar el texto de un PDF online",
      lead: "Haz clic en cualquier párrafo y reescríbelo.",
      cta: "Elegir un PDF para editar",
      steps: [
        { title: "Abre tu PDF", body: "Selecciónalo o suéltalo en cualquier parte de esta página." },
        { title: "Haz clic y escribe", body: "Haz clic en un párrafo para reescribirlo; arrástralo para moverlo. Cambia la fuente, el tamaño, el color y la alineación en el panel lateral." },
        { title: "Guarda", body: "Guardar escribe los cambios en el archivo de tu dispositivo." },
      ],
      about: [
        "Muchos editores de PDF solo te dejan añadir texto encima de una página, o tapar las palabras antiguas con un recuadro blanco y escribir encima. OnePDF cambia las palabras en sí: haz clic en un párrafo y reescríbelo con la fuente que ya usa el documento, con su grosor, inclinación, espaciado y subrayado, para que el cambio no se note. Arrastra un párrafo para moverlo.",
        "La fuente, el tamaño, el color, la negrita, la cursiva, la alineación, el interlineado y el espaciado entre letras se pueden cambiar en cualquier fragmento de texto, y los caracteres que no tiene la fuente del documento, como un símbolo de moneda u otra escritura, se dibujan con una fuente que sí los tiene, incrustada por ti. Las páginas escaneadas se pueden editar tras el OCR. El PDF se edita en tu dispositivo.",
      ],
      features: [
        { title: "Con las fuentes del propio documento", body: "El texto reescrito usa la fuente que ya tiene el PDF, con su grosor, inclinación, espaciado y subrayado, para que el cambio no se note." },
        { title: "Todo lo que tiene un procesador de textos", body: "Fuente, tamaño, negrita, cursiva, subrayado, color, alineación, interlineado, espaciado entre letras y mayúsculas, en cualquier fragmento de texto." },
        { title: "Cualquier idioma", body: "Escribe el signo del naira, acentos yoruba, árabe o hindi: se busca e incrusta una fuente con esos caracteres." },
        { title: "Edita documentos escaneados", body: "Aplica el OCR a un escaneo y sus palabras se convierten en texto editable en la página." },
      ],
      faq: [
        { q: "¿Puedo editar el texto que ya tiene un PDF, no solo añadir texto nuevo?", a: "Sí. Haz clic en cualquier párrafo para reescribirlo donde está, y arrástralo para moverlo." },
        { q: "¿Mis cambios coincidirán con el resto del documento?", a: "Sí. Las palabras nuevas usan la fuente incrustada del documento, con su tamaño, grosor, color y espaciado." },
        { q: "¿Puedo editar un PDF escaneado?", a: "Sí. Aplica el OCR desde la lista de herramientas; las palabras reconocidas se pueden editar como cualquier otro texto." },
        { q: "¿Se sube mi PDF?", a: upload },
        { q: "¿Necesito una cuenta?", a: "No. Abre un archivo y empieza a editar: ninguna herramienta necesita cuenta. Inicia sesión con una cuenta de TensorActivity si quieres que se guarden tus archivos en todos los dispositivos donde inicies sesión." },
      ],
    },
    "add-text-to-pdf": {
      name: "Añadir texto a PDF",
      action: "añadir texto a un PDF",
      title: "Añadir texto a PDF[[ gratis]] – Escribe en cualquier lugar | OnePDF",
      description:
        "Escribe en un PDF[[ gratis]]: añade texto en cualquier parte de la página con la fuente, el tamaño y el color que quieras, y guárdalo. En tu navegador, sin subir nada.",
      h1: "Añadir texto a un PDF",
      lead: "Escribe palabras nuevas en cualquier parte de una página: rellena un hueco, rotula un dibujo, añade una nota a un formulario.",
      cta: "Elegir un PDF",
      steps: [
        { title: "Abre tu PDF", body: "Selecciónalo o suéltalo en esta página." },
        { title: "Escribe tus palabras", body: "Escríbelas en el panel lateral y arrastra un cuadro en la página donde deben ir." },
        { title: "Guarda", body: "Guardar escribe el texto en el PDF." },
      ],
      about: [
        "A veces necesitas escribir sobre un PDF en lugar de cambiarlo: rellenar un hueco de un formulario sin campos, rotular un dibujo, añadir una fecha o una nota. Escribe tus palabras en el panel lateral, arrastra un cuadro en la página donde deben ir y elige la fuente, el tamaño y el color.",
        "Las palabras se añaden como texto de verdad, así que se pueden buscar y copiar, y puedes hacer clic en ellas después para reescribirlas, cambiar su estilo o moverlas. También funciona en páginas escaneadas, donde el texto queda encima del escaneo.",
      ],
      features: [
        { title: "Texto de verdad, no una imagen", body: "Las palabras añadidas se pueden buscar, copiar y editar después." },
        { title: "El estilo que elijas", body: "Elige la fuente, el tamaño y el color, y cámbialos cuando quieras." },
        { title: "Cualquier carácter", body: "Los símbolos de moneda, los acentos y otras escrituras se dibujan con una fuente que los tenga." },
      ],
      faq: [
        { q: "¿Puedo cambiar el texto después de añadirlo?", a: "Sí. Haz clic en él para reescribirlo o cambiar su estilo, o arrástralo a otro sitio." },
        { q: "¿Puedo escribir en un documento escaneado?", a: "Sí. El texto añadido queda encima del escaneo como en cualquier otra página." },
        { q: "¿Se sube mi PDF?", a: upload },
      ],
    },
    "annotate-pdf": {
      name: "Anotar PDF",
      action: "resaltar y comentar un PDF",
      title: "Anotar PDF[[ gratis]] – Resalta, comenta y dibuja | OnePDF",
      description:
        "Resalta, subraya y comenta un PDF[[ gratis]]. Añade notas, formas, flechas, sellos y dibujos que muestra cualquier lector de PDF. Sin subir nada.",
      h1: "Resaltar y comentar un PDF",
      lead: "Marca un PDF como lo harías en papel: resaltados, notas, flechas y sellos, como anotaciones estándar que cualquier lector muestra.",
      cta: "Elegir un PDF",
      steps: [
        { title: "Abre tu PDF", body: "Selecciónalo o suéltalo aquí." },
        { title: "Márcalo", body: "Arrastra sobre las palabras para resaltarlas, o elige una nota, una forma, una flecha o un lápiz." },
        { title: "Guarda", body: "Tus marcas se guardan como anotaciones estándar." },
      ],
      about: [
        "Resaltados, subrayados, tachados, notas, cuadros de texto, formas, flechas, trazos a mano alzada y sellos como APROBADO, PAGADO y BORRADOR se guardan como anotaciones PDF estándar. Se ven en Adobe Reader, los navegadores, Vista Previa y cualquier otro lector de PDF, separadas del contenido propio de la página.",
        "La página Todos los comentarios muestra cada comentario y marca del archivo, así que un documento revisado se puede repasar nota por nota.",
      ],
      features: [
        { title: "Marcas de texto", body: "Resalta, subraya, tacha o marca con una línea ondulada palabras, en cualquier color." },
        { title: "Notas y cuadros de texto", body: "Fija un comentario en un punto, o escribe en un cuadro de la página." },
        { title: "Formas, flechas y trazos", body: "Rectángulos, círculos, líneas, flechas, polígonos y dibujo a mano alzada." },
        { title: "Sellos", body: "APROBADO, PAGADO, BORRADOR y más, del tamaño del cuadro que dibujes." },
      ],
      faq: [
        { q: "¿Los demás verán mis resaltados y comentarios?", a: "Sí. Son anotaciones PDF estándar, que muestran Adobe Reader, los navegadores, Vista Previa y cualquier otro lector." },
        { q: "¿Puedo ver todos los comentarios en un solo lugar?", a: "Sí. La página Todos los comentarios muestra cada comentario y marca del archivo." },
        { q: "¿Se sube mi PDF?", a: upload },
      ],
    },
    "add-image-to-pdf": {
      name: "Añadir imagen a PDF",
      action: "añadir una imagen a un PDF",
      title: "Añadir imagen a PDF[[ gratis]] – Inserta JPG o PNG | OnePDF",
      description:
        "Inserta una imagen en un PDF[[ gratis]]: un logotipo, una foto o una firma escaneada, colocada y ajustada donde la dibujes. Sin necesidad de subir nada.",
      h1: "Añadir una imagen a un PDF",
      lead: "Pon un logotipo, una foto o una firma escaneada en cualquier página, del tamaño y en el lugar que elijas.",
      cta: "Elegir un PDF",
      steps: [
        { title: "Abre tu PDF", body: "Selecciónalo o suéltalo en esta página." },
        { title: "Coloca la imagen", body: "Elige un JPG o PNG en el panel lateral y arrastra un cuadro en la página." },
        { title: "Guarda", body: "La imagen se guarda en el PDF." },
      ],
      about: [
        "Pon un logotipo en un membrete, una foto en un informe o una firma escaneada en un contrato. Elige un JPG o PNG, arrastra un cuadro en la página y la imagen se ajusta sin deformarse; un PNG transparente queda en la página sin ningún cuadrado blanco alrededor.",
        "Las imágenes que añades se pueden seguir moviendo, redimensionando y eliminando después. Para poner la misma imagen en todas las páginas, tenue y en diagonal, usa Marca de agua en PDF.",
      ],
      features: [
        { title: "Conserva sus proporciones", body: "La imagen se ajusta al cuadro que dibujas sin estirarse." },
        { title: "PNG transparentes", body: "Los logotipos y firmas con fondo transparente quedan limpios en la página." },
        { title: "Muévela y redimensiónala después", body: "Las imágenes que añades se pueden mover, redimensionar y eliminar más tarde." },
      ],
      faq: [
        { q: "¿Qué formatos de imagen puedo añadir?", a: "JPG y PNG, incluidos los PNG con transparencia." },
        { q: "¿Se sube mi PDF?", a: upload },
      ],
    },
    "fill-pdf-form": {
      name: "Rellenar formulario PDF",
      action: "rellenar un formulario PDF",
      title: "Rellenar formulario PDF online[[ gratis]] | OnePDF",
      description:
        "Rellena formularios PDF[[ gratis]]: escribe en los campos de texto, marca casillas y elige opciones, y después guarda o integra el formulario. Sin subir nada.",
      h1: "Rellenar un formulario PDF",
      lead: "Escribe en los propios campos de un formulario, marca sus casillas y elige sus opciones.",
      cta: "Elegir un formulario",
      steps: [
        { title: "Abre tu formulario", body: "Selecciona el formulario PDF o suéltalo aquí." },
        { title: "Rellena los campos", body: "Cada campo aparece en el panel lateral: escribe, marca o elige." },
        { title: "Guarda o integra", body: "Guarda el formulario relleno, o intégralo en la página para enviarlo." },
      ],
      about: [
        "Muchos formularios PDF traen campos incorporados: cuadros de texto, casillas, botones de opción y listas desplegables. OnePDF muestra cada campo en el panel lateral, así que puedes rellenar un formulario largo de arriba abajo sin buscar la siguiente casilla, y guarda las respuestas en los propios campos del formulario.",
        "Cuando termines, integra el formulario para que las respuestas formen parte de la página y nadie pueda cambiarlas. Un formulario que es solo una página impresa con líneas se puede rellenar con Añadir texto y firmar con Firmar PDF.",
      ],
      features: [
        { title: "Los campos del propio formulario", body: "Campos de texto, casillas, botones de opción y listas desplegables se rellenan como los define el formulario." },
        { title: "¿Sin campos? Escribe igualmente", body: "Para un formulario que es solo una página impresa, usa Añadir texto para escribir sobre las líneas." },
        { title: "Intégralo al terminar", body: "Haz que las respuestas formen parte de la página para que nadie pueda cambiarlas." },
      ],
      faq: [
        { q: "¿Y si mi formulario PDF no tiene campos rellenables?", a: "Usa Añadir texto para escribir en cualquier parte de la página, y Firmar para añadir tu firma." },
        { q: "¿También puedo firmar el formulario?", a: "Sí. Dibuja tu firma, coloca una imagen de tu firma o firma con un certificado desde la página Firmar." },
        { q: "¿Se sube mi formulario?", a: upload },
      ],
    },
    "sign-pdf": {
      name: "Firmar PDF",
      action: "firmar un PDF",
      title: "Firmar PDF[[ gratis]] – Firma a mano o digitalmente | OnePDF",
      description:
        "Firma un PDF[[ gratis]]: dibuja tu firma, añade una imagen de tu firma, o firma y certifica con un certificado digital. Privado, sin subir nada.",
      h1: "Firmar un PDF",
      lead: "Dibuja tu firma en la página, o firma con un certificado para que cualquiera pueda comprobar que el documento no ha cambiado desde entonces.",
      cta: "Elegir un PDF para firmar",
      steps: [
        { title: "Abre tu PDF", body: "Selecciona el documento o suéltalo en esta página." },
        { title: "Fírmalo", body: "Dibuja con el lápiz, coloca una imagen de tu firma o elige un certificado." },
        { title: "Guarda", body: "Guarda el PDF firmado en tu dispositivo." },
      ],
      about: [
        "Hay dos formas de firmar un PDF. Una firma dibujada es una imagen de tu letra en la página: dibújala o coloca una imagen de ella. Una firma digital es criptográfica: registra quién firmó, con un certificado, y los lectores de PDF pueden comprobar que nada ha cambiado desde entonces.",
        "Usa un certificado emitido a tu nombre, o crea uno autofirmado en la página Firmar. Tu certificado y su contraseña se usan en tu dispositivo y nunca se suben, hayas iniciado sesión o no.",
      ],
      features: [
        { title: "Dibújala", body: "Firma con el ratón, el panel táctil o el dedo, en cualquier color." },
        { title: "Firmas digitales", body: "Firma o certifica con tu propio certificado .p12 o .pfx, o crea uno nuevo aquí." },
        { title: "Comprueba las firmas", body: "Mira si las firmas que ya tiene un documento están intactas y quién lo firmó." },
      ],
      faq: [
        { q: "¿Qué diferencia hay entre dibujar y una firma digital?", a: "Una firma dibujada es una imagen de tu letra en la página. Una firma digital es criptográfica: los lectores de PDF pueden comprobar quién firmó y si algo cambió después." },
        { q: "¿Necesito un certificado para firmar?", a: "Solo para una firma digital. Puedes usar uno emitido a tu nombre, o crear uno autofirmado en la página Firmar. Dibujar una firma no necesita nada." },
        { q: "¿Se suben mi PDF o mi certificado?", a: `${upload} Tu certificado y su contraseña nunca se suben, hayas iniciado sesión o no.` },
      ],
    },
    "redact-pdf": {
      name: "Censurar PDF",
      action: "censurar un PDF",
      title: "Censurar PDF[[ gratis]] – Elimina texto para siempre | OnePDF",
      description:
        "Censura un PDF[[ gratis]]: tapa texto e imágenes y elimina para siempre lo que hay debajo, para que no se pueda copiar ni buscar. Sin subir nada.",
      h1: "Censurar un PDF",
      lead: "Tapa nombres, números e imágenes.",
      cta: "Elegir un PDF",
      steps: [
        { title: "Abre tu PDF", body: "Selecciónalo o suéltalo en esta página." },
        { title: "Marca lo que hay que quitar", body: "Arrastra cuadros sobre el texto y las imágenes que quieres censurar." },
        { title: "Aplica y guarda", body: "Aplicar elimina el contenido y reescribe el archivo para que no quede ninguna copia." },
      ],
      about: [
        "Un recuadro negro dibujado sobre un texto lo oculta en pantalla, pero las palabras suelen seguir en el archivo, donde cualquiera puede seleccionarlas, copiarlas o buscarlas. La censura de verdad las elimina. OnePDF borra de la página el texto y las imágenes que quedan bajo cada recuadro y después reconstruye el archivo para que ninguna versión anterior los conserve.",
        "Cada zona marcada aparece en una lista antes de aplicar, así que puedes revisarlas y quitar las que quieras. La censura se hace en tu dispositivo; para la máxima privacidad, censura sin iniciar sesión, así el original sin censurar nunca se guarda en una cuenta.",
      ],
      features: [
        { title: "Eliminado de verdad", body: "Las palabras bajo una censura se borran de la página, así que no se pueden seleccionar, copiar ni buscar." },
        { title: "Sin copias ocultas", body: "El archivo se reescribe tras la censura, así que el texto original no queda en una versión anterior." },
        { title: "Revisa antes de aplicar", body: "Cada zona marcada aparece en una lista; quita las que quieras antes de aplicar." },
      ],
      faq: [
        { q: "¿El texto censurado desaparece de verdad?", a: "Sí. El texto y las imágenes bajo cada recuadro se borran de la página, y el archivo se reconstruye para que ninguna versión anterior los conserve." },
        { q: "¿Puedo deshacer una censura?", a: "Antes de aplicarla, sí: las marcas se pueden quitar de la lista. Después de aplicar y guardar, el contenido desaparece para siempre." },
        { q: "¿Se sube mi PDF?", a: `${upload} Esto importa sobre todo en un documento que vas a censurar: con la sesión iniciada, el archivo se guarda en tu cuenta al abrirlo, sin censurar, y se sustituye por el archivo censurado al guardar. Para que el original no quede en tu cuenta, censúralo sin iniciar sesión o elige «Guardar solo en este dispositivo» para él.` },
      ],
    },
    "watermark-pdf": {
      name: "Marca de agua en PDF",
      action: "añadir una marca de agua a un PDF",
      title: "Marca de agua en PDF[[ gratis]] – Texto o logotipo | OnePDF",
      description:
        "Pon una marca de agua a un PDF[[ gratis]]: CONFIDENCIAL, BORRADOR o tu logotipo en todas las páginas, con el ángulo y la opacidad que elijas. Sin subir nada.",
      h1: "Añadir una marca de agua a un PDF",
      lead: "Estampa texto o un logotipo en las páginas: tenue, en diagonal, en todas las páginas o en las que elijas.",
      cta: "Elegir un PDF",
      steps: [
        { title: "Abre tu PDF", body: "Selecciónalo o suéltalo aquí." },
        { title: "Configura la marca de agua", body: "Escribe el texto o elige una imagen, y ajusta su tamaño, color, ángulo y opacidad." },
        { title: "Aplica y guarda", body: "La marca de agua se añade a las páginas; guarda para conservarla." },
      ],
      about: [
        "Marca un documento como CONFIDENCIAL o BORRADOR, o pon tu logotipo en todas las páginas. Escribe el texto o elige un PNG o JPG, y ajusta el tamaño, el color, el ángulo y la opacidad: en diagonal y tenue, o recta y marcada.",
        "Aplícala a todas las páginas o a un intervalo. Una marca de agua añadida con OnePDF se puede volver a quitar con OnePDF, antes o después de guardar.",
      ],
      features: [
        { title: "Texto o imagen", body: "Palabras como CONFIDENCIAL o BORRADOR, o tu logotipo en PNG o JPG." },
        { title: "El ángulo y la opacidad que quieras", body: "En diagonal, recta o cualquier punto intermedio, tan tenue o marcada como quieras." },
        { title: "Todas las páginas o algunas", body: "Pon la marca de agua en todo el documento o en un intervalo de páginas." },
      ],
      faq: [
        { q: "¿Puedo usar mi logotipo como marca de agua?", a: "Sí. Elige un PNG o JPG; los PNG transparentes funcionan mejor." },
        { q: "¿Puedo quitar una marca de agua después?", a: "Una marca de agua añadida aquí se puede volver a quitar con OnePDF antes o después de guardar." },
        { q: "¿Se sube mi PDF?", a: upload },
      ],
    },
    "add-page-numbers-to-pdf": {
      name: "Numerar páginas",
      action: "numerar las páginas de un PDF",
      title: "Numerar páginas de un PDF[[ gratis]] | OnePDF",
      description:
        "Numera las páginas de un PDF[[ gratis]]: elige dónde, el número inicial y un prefijo como «Página». También encabezados y pies. Sin subir nada.",
      h1: "Añadir números de página a un PDF",
      lead: "Numera todas las páginas: abajo en el centro, arriba a la derecha o donde quieras, empezando por cualquier número.",
      cta: "Elegir un PDF",
      steps: [
        { title: "Abre tu PDF", body: "Selecciónalo o suéltalo en esta página." },
        { title: "Elige el estilo", body: "Posición, primer número, prefijo y tamaño, o una línea de encabezado y pie." },
        { title: "Aplica y guarda", body: "Se añaden los números; guarda para conservarlos." },
      ],
      about: [
        "Numera las páginas arriba o abajo, a la izquierda, en el centro o a la derecha, empezando por cualquier número, con ceros delante como 001 si quieres, y con una palabra como «Página» delante del número.",
        "Elige qué páginas numerar, para que una portada pueda quedar sin número, y añade a la vez una línea de encabezado o pie en todas las páginas. Numerar después de unir da una sola secuencia en lo que eran archivos separados.",
      ],
      features: [
        { title: "Seis posiciones", body: "Arriba o abajo; a la izquierda, en el centro o a la derecha." },
        { title: "Tu propio formato", body: "Empieza por cualquier número, rellena con ceros como 001 y añade palabras como «Página» delante." },
        { title: "Encabezados y pies", body: "Añade también una línea de texto arriba o abajo de cada página." },
      ],
      faq: [
        { q: "¿Puedo empezar a numerar desde un número distinto de 1?", a: "Sí. Indica el primer número y elige qué páginas numerar." },
        { q: "¿Se sube mi PDF?", a: upload },
      ],
    },
    "merge-pdf": {
      name: "Unir PDF",
      action: "unir archivos PDF",
      title: "Unir PDF[[ gratis]] – Combina archivos PDF en segundos | OnePDF",
      description:
        "Une archivos PDF en uno solo[[ gratis]]. Ponlos en el orden que quieras y combínalos en segundos, en tu navegador, así tus archivos nunca se suben.",
      h1: "Unir archivos PDF",
      lead: "Combina varios PDF en un solo documento, en el orden que elijas.",
      cta: "Elegir archivos PDF",
      steps: [
        { title: "Elige tus PDF", body: "Selecciona dos o más archivos a la vez, o suéltalos en esta página." },
        { title: "Ponlos en orden", body: "El primero se abre; los demás esperan en la lista Unir, donde puedes reordenarlos." },
        { title: "Une y guarda", body: "Pulsa Unir y después Guardar el PDF combinado." },
      ],
      about: [
        "La unión se hace en tu ordenador, así que no hay que esperar a ninguna subida ni hay más límite de archivos que la memoria de tu dispositivo. Elige los PDF a la vez: el primero se abre y los demás esperan en la lista Unir, donde puedes ordenarlos antes de pulsar Unir.",
        "El primer archivo se conserva tal cual y las páginas de los demás se añaden detrás, sea cual sea su tamaño. Antes de guardar puedes seguir reordenando, girando o eliminando páginas del documento unido, numerar sus páginas o comprimirlo.",
      ],
      features: [
        { title: "Cualquier número de archivos", body: "Une tantos PDF como quieras, sean del tamaño de página que sean." },
        { title: "El primer archivo, intacto", body: "El primer PDF se conserva tal cual y las páginas de los demás archivos se añaden detrás." },
        { title: "Edita el resultado", body: "Reordena, elimina o gira páginas del PDF unido antes de guardarlo." },
      ],
      faq: [
        { q: "¿Hay un límite de PDF que pueda unir?", a: "No hay un límite fijo, solo la memoria de tu dispositivo. La unión se hace en tu ordenador, no en un servidor." },
        { q: "¿Puedo cambiar el orden?", a: "Sí. Mueve los archivos arriba y abajo en la lista Unir antes de unir, y las páginas en el panel Páginas después." },
        { q: "¿Se suben mis archivos?", a: upload },
      ],
    },
    "split-pdf": {
      name: "Dividir PDF",
      action: "dividir un PDF",
      title: "Dividir PDF[[ gratis]] – Separa páginas en archivos nuevos | OnePDF",
      description:
        "Divide un PDF en archivos separados[[ gratis]]: cada página por su cuenta, o intervalos como 1-3, 4-9. Funciona en tu navegador, sin subir nada.",
      h1: "Dividir un PDF",
      lead: "Divide un PDF en archivos más pequeños: uno por página, o los intervalos de páginas que escribas.",
      cta: "Elegir un PDF",
      steps: [
        { title: "Abre tu PDF", body: "Selecciónalo o suéltalo en esta página." },
        { title: "Elige cómo dividir", body: "Cada página como su propio archivo, o intervalos como 1-3, 5, 8-10." },
        { title: "Guarda los archivos", body: "Elige una carpeta y cada parte se guarda como su propio PDF." },
      ],
      about: [
        "Divide un PDF largo en un archivo por página, o en los intervalos que escribas, como 1-3, 5, 8-10. Cada parte se guarda como su propio PDF en la carpeta que elijas, numerada en orden, y el original no cambia.",
        "Es la forma más rápida de enviar un solo capítulo, separar documentos escaneados que se pasaron juntos o sacar las páginas que alguien tiene que firmar.",
      ],
      features: [
        { title: "Por página o por intervalo", body: "Un archivo por página, o exactamente los intervalos que escribas." },
        { title: "Directo a una carpeta", body: "Todas las partes van a la carpeta que elijas, numeradas en orden." },
        { title: "El original, intacto", body: "Dividir escribe archivos nuevos; tu PDF no cambia." },
      ],
      faq: [
        { q: "¿Cómo extraigo solo unas pocas páginas?", a: "Escribe un intervalo como 2-4 y guárdalo, o usa Extraer páginas." },
        { q: "¿Se sube mi PDF?", a: upload },
      ],
    },
    "compress-pdf": {
      name: "Comprimir PDF",
      action: "comprimir un PDF",
      title: "Comprimir PDF[[ gratis]] – Reduce el tamaño de un PDF | OnePDF",
      description:
        "Comprime un PDF[[ gratis]] y hazlo lo bastante pequeño para enviarlo por correo. Tres niveles y el texto sigue nítido. No se sube nada: funciona en tu dispositivo.",
      h1: "Comprimir un PDF",
      lead: "Reduce un PDF para el correo y la web eligiendo cuánto se comprimen las imágenes, mientras el texto sigue nítido.",
      cta: "Elegir un PDF",
      steps: [
        { title: "Abre tu PDF", body: "Selecciónalo o suéltalo en esta página. Se muestra su tamaño actual." },
        { title: "Elige un nivel", body: "Ligero mantiene las imágenes a tamaño completo; Equilibrado las reduce; Mínimo es para el correo." },
        { title: "Comprime y guarda", body: "Mira cuánto se ha reducido y después descárgalo o guárdalo." },
      ],
      about: [
        "La mayor parte del tamaño de un PDF grande suelen ser sus imágenes: escaneos, fotos e imágenes pegadas a la máxima resolución de la cámara. OnePDF las reduce y las recomprime, recorta las fuentes incrustadas a las letras que usa el documento y elimina imágenes repetidas y objetos sin uso. El texto y los dibujos vectoriales nunca se tocan, así que siguen nítidos en todos los niveles.",
        "Ligero mantiene las imágenes a tamaño completo, Equilibrado las reduce y Mínimo deja un archivo para el correo y la web. Ves cuánto se ha reducido antes de guardar, y si un nivel no lo hace más pequeño, el archivo se queda exactamente como estaba.",
      ],
      features: [
        { title: "El texto sigue nítido", body: "Solo se reducen y recomprimen las imágenes; el texto y los dibujos no se tocan." },
        { title: "Fuentes recortadas", body: "Las fuentes incrustadas se reducen a las letras que usa el documento." },
        { title: "Sin duplicados", body: "Se eliminan del archivo las imágenes repetidas y los objetos sin uso." },
      ],
      faq: [
        { q: "¿Comprimir reduce la calidad?", a: "El texto y los dibujos vectoriales mantienen toda su calidad en todos los niveles. Las imágenes se reducen y recomprimen más en Equilibrado y Mínimo." },
        { q: "¿Y si el archivo no se reduce?", a: "Si un nivel no lo hace más pequeño, el archivo se queda exactamente como estaba, y puedes probar un nivel más fuerte." },
        { q: "¿Se sube mi PDF?", a: upload },
      ],
    },
    "rotate-pdf": {
      name: "Girar PDF",
      action: "girar las páginas de un PDF",
      title: "Girar PDF[[ gratis]] – Rota páginas y guárdalas | OnePDF",
      description:
        "Gira páginas de un PDF[[ gratis]]: rota una página o todo el documento 90° y guárdalo así. Funciona en tu navegador, sin subir nada.",
      h1: "Girar páginas de un PDF",
      lead: "Pon bien las páginas de lado o al revés: una a una o todas a la vez, y guárdalas así.",
      cta: "Elegir un PDF",
      steps: [
        { title: "Abre tu PDF", body: "Selecciónalo o suéltalo en esta página." },
        { title: "Gira las páginas", body: "En el panel Páginas, gira a la izquierda o a la derecha la página que ves." },
        { title: "Guarda", body: "Las páginas quedan giradas se abra donde se abra el PDF." },
      ],
      about: [
        "Las páginas escaneadas a menudo salen de lado o al revés. Gíralas en el panel Páginas, una a una, y el giro se escribe en el archivo, así que cada página queda bien en cualquier lector, no solo en tu pantalla.",
        "Deshacer también funciona con los giros. El mismo panel reordena, copia y elimina páginas, así que un escaneo se puede arreglar de una vez.",
      ],
      features: [
        { title: "Guardado en el archivo", body: "El giro se escribe en el PDF, no solo en tu vista." },
        { title: "Página a página", body: "Gira solo las páginas que lo necesitan." },
        { title: "Deshacer", body: "¿Has cambiado de idea? Deshacer también funciona con los giros." },
      ],
      faq: [
        { q: "¿Se mantendrá el giro cuando envíe el PDF?", a: "Sí. Se guarda en el archivo, así que cualquier lector muestra la página girada." },
        { q: "¿Se sube mi PDF?", a: upload },
      ],
    },
    "delete-pdf-pages": {
      name: "Eliminar páginas de PDF",
      action: "eliminar páginas de un PDF",
      title: "Eliminar páginas de PDF[[ gratis]] – Quita páginas | OnePDF",
      description:
        "Elimina páginas de un PDF[[ gratis]]: quita páginas en blanco, sobrantes o privadas y guarda el resto. Funciona en tu navegador; no se sube nada.",
      h1: "Eliminar páginas de un PDF",
      lead: "Quita las páginas que no necesitas y quédate con el resto.",
      cta: "Elegir un PDF",
      steps: [
        { title: "Abre tu PDF", body: "Selecciónalo o suéltalo en esta página." },
        { title: "Elimina páginas", body: "Ve a una página y elimínala en el panel Páginas." },
        { title: "Guarda", body: "Guarda el PDF sin esas páginas." },
      ],
      about: [
        "Quita las páginas en blanco de un escaneo, la portada que alguien añadió o las páginas con datos que no quieres enviar. Recorre el documento y elimina páginas en el panel Páginas; Deshacer recupera la que no era hasta que guardes.",
        "Para quedarte solo con unas pocas páginas de un documento largo, Extraer páginas es más rápido: escribe los intervalos que quieres y guárdalos como un archivo nuevo.",
      ],
      features: [
        { title: "Página a página", body: "Recorre el documento y elimina exactamente las páginas que elijas." },
        { title: "Deshacer", body: "¿Has eliminado la página equivocada? Deshacer la recupera." },
        { title: "O quédate solo con algunas", body: "Para conservar solo unas pocas páginas, usa Extraer páginas." },
      ],
      faq: [
        { q: "¿Puedo recuperar una página eliminada?", a: "Sí, con Deshacer, hasta que guardes. Después de guardar, vuelve a abrir el archivo original." },
        { q: "¿Se sube mi PDF?", a: upload },
      ],
    },
    "organize-pdf": {
      name: "Organizar PDF",
      action: "organizar las páginas de un PDF",
      title: "Organizar PDF[[ gratis]] – Reordena, añade y copia páginas | OnePDF",
      description:
        "Organiza un PDF[[ gratis]]: reordena páginas, añade páginas en blanco, duplícalas, gíralas y elimínalas, y guarda. En tu navegador, sin subir nada.",
      h1: "Organizar las páginas de un PDF",
      lead: "Pon las páginas en orden, añade páginas en blanco, cópialas, gíralas y elimínalas: todo en un mismo sitio.",
      cta: "Elegir un PDF",
      steps: [
        { title: "Abre tu PDF", body: "Selecciónalo o suéltalo en esta página." },
        { title: "Reorganiza", body: "Mueve antes o después la página que ves, cópiala, añade una página en blanco, gírala o elimínala." },
        { title: "Guarda", body: "Guarda el PDF reorganizado." },
      ],
      about: [
        "El panel Páginas es donde se ordena un PDF: mueve una página antes o después, inserta páginas en blanco, duplica una página, gírala o elimínala, con deshacer en cada paso.",
        "Para traer páginas de otros PDF, únelos primero y después ordena aquí todas las páginas. El resultado se guarda como un solo PDF en tu dispositivo.",
      ],
      features: [
        { title: "Reordenar", body: "Mueve cualquier página antes o después en el documento." },
        { title: "Añadir y duplicar", body: "Inserta páginas en blanco y copia las que ya hay." },
        { title: "Todas las herramientas de páginas juntas", body: "Gira y elimina desde el mismo panel, con deshacer en cada paso." },
      ],
      faq: [
        { q: "¿Puedo combinar páginas de otros PDF?", a: "Sí. Usa Unir PDF para añadir otros archivos y después reordena aquí sus páginas." },
        { q: "¿Se sube mi PDF?", a: upload },
      ],
    },
    "extract-pdf-pages": {
      name: "Extraer páginas de PDF",
      action: "extraer páginas de un PDF",
      title: "Extraer páginas de PDF[[ gratis]] – Quédate con las que necesitas | OnePDF",
      description:
        "Extrae páginas de un PDF a un archivo nuevo[[ gratis]]: escribe intervalos como 2-5, 9 y guarda solo esas. Privado: no se sube nada.",
      h1: "Extraer páginas de un PDF",
      lead: "Guarda solo las páginas que necesitas como un PDF nuevo, dejando el original como está.",
      cta: "Elegir un PDF",
      steps: [
        { title: "Abre tu PDF", body: "Selecciónalo o suéltalo en esta página." },
        { title: "Escribe las páginas", body: "Indica intervalos como 2-5, 9 en el panel Dividir." },
        { title: "Guarda el PDF nuevo", body: "Las páginas que elegiste se guardan como su propio archivo." },
      ],
      about: [
        "Escribe las páginas que necesitas, como páginas sueltas e intervalos del tipo 2-5, 9, y se guardan como un PDF nuevo. Varios intervalos se convierten en varios archivos de una vez, y el original conserva todas sus páginas.",
        "Extraer y Dividir son la misma herramienta: Dividir también puede guardar cada página como su propio archivo.",
      ],
      features: [
        { title: "Intervalos exactos", body: "Páginas sueltas e intervalos, en cualquier combinación." },
        { title: "El original, sin cambios", body: "Se escribe un archivo nuevo; tu PDF conserva todas sus páginas." },
        { title: "Varios a la vez", body: "Varios intervalos se convierten en varios archivos de una sola vez." },
      ],
      faq: [
        { q: "¿Qué diferencia hay entre Extraer y Dividir?", a: "Son la misma herramienta: Extraer guarda los intervalos que escribes, y Dividir también puede guardar cada página como su propio archivo." },
        { q: "¿Se sube mi PDF?", a: upload },
      ],
    },
    "protect-pdf": {
      name: "Proteger PDF",
      action: "proteger un PDF con contraseña",
      title: "Proteger PDF con contraseña[[ gratis]] – Cifra un PDF | OnePDF",
      description:
        "Protege un PDF con contraseña[[ gratis]]: cífralo para que solo se abra con tu contraseña. Se hace en tu dispositivo, así que el archivo nunca sale de él.",
      h1: "Proteger un PDF con contraseña",
      lead: "Bloquea un PDF con una contraseña, para que solo puedan abrirlo las personas a las que se la des.",
      cta: "Elegir un PDF",
      steps: [
        { title: "Abre tu PDF", body: "Selecciónalo o suéltalo en esta página." },
        { title: "Pon una contraseña", body: "Escríbela dos veces en el panel Contraseña." },
        { title: "Guarda", body: "El PDF guardado pide la contraseña antes de abrirse." },
      ],
      about: [
        "Una contraseña puesta aquí cifra el contenido del archivo, así que el PDF no se puede abrir sin ella en ningún lector. No es una simple marca que un lector pueda ignorar.",
        "La contraseña y el archivo se quedan en tu dispositivo. Guarda bien la contraseña: no se puede recuperar, y eso es lo que la hace segura. Para cambiarla o quitarla después, abre el PDF con la contraseña y usa el panel Contraseña.",
      ],
      features: [
        { title: "Cifrado, no solo marcado", body: "El contenido del archivo se cifra con tu contraseña." },
        { title: "Cámbiala o quítala después", body: "Ábrelo con la contraseña para poner una nueva o quitarla." },
        { title: "Privado por diseño", body: "La contraseña y el archivo nunca salen de tu dispositivo." },
      ],
      faq: [
        { q: "¿Y si olvido la contraseña?", a: "No se puede recuperar; eso es lo que la hace segura. Guárdala en un lugar seguro." },
        { q: "¿Puedo quitar la contraseña después?", a: "Sí. Abre el PDF con su contraseña y quítala en el panel Contraseña; consulta Desbloquear PDF." },
        { q: "¿Se suben mi PDF o mi contraseña?", a: upload },
      ],
    },
    "unlock-pdf": {
      name: "Desbloquear PDF",
      action: "quitar la contraseña de un PDF",
      title: "Desbloquear PDF[[ gratis]] – Quita la contraseña de un PDF | OnePDF",
      description:
        "Quita la contraseña de un PDF que puedes abrir[[, gratis]]: escríbela una vez y guarda una copia que se abre sin ella. En tu navegador, sin subir nada.",
      h1: "Quitar la contraseña de un PDF",
      lead: "Abre el PDF con su contraseña una vez y guarda una copia sin ella.",
      cta: "Elegir un PDF bloqueado",
      steps: [
        { title: "Abre tu PDF", body: "Selecciónalo y escribe su contraseña cuando te la pida." },
        { title: "Quita la contraseña", body: "En el panel Contraseña, quítala." },
        { title: "Guarda", body: "La copia guardada se abre sin contraseña." },
      ],
      about: [
        "Escribir una contraseña cada vez que abres tu propio extracto o tu nómina cansa. Abre el PDF con su contraseña una vez, quítala en el panel Contraseña y guarda una copia que se abre sin ella. Las páginas, el texto, los formularios y los marcadores se quedan como estaban.",
        "OnePDF no rompe contraseñas: necesitas conocerla. La contraseña se usa en tu dispositivo y nunca se envía a ningún sitio.",
      ],
      features: [
        { title: "Para archivos que puedes abrir", body: "Necesitas la contraseña una vez; OnePDF no rompe contraseñas." },
        { title: "Nada más cambia", body: "Las páginas, el texto, los formularios y los marcadores se quedan como estaban." },
        { title: "En tu dispositivo", body: "La contraseña nunca se envía a ningún sitio." },
      ],
      faq: [
        { q: "¿Puede OnePDF desbloquear un PDF sin la contraseña?", a: "No. Necesitas conocer la contraseña para abrir el archivo; después OnePDF guarda una copia sin ella." },
        { q: "¿Se suben mi PDF o mi contraseña?", a: upload },
      ],
    },
    "ocr-pdf": {
      name: "OCR PDF",
      action: "aplicar OCR a un PDF escaneado",
      title: "OCR PDF[[ gratis]] – Haz editables los PDF escaneados | OnePDF",
      description:
        "Aplica OCR a un PDF escaneado[[ gratis]]: reconoce sus palabras para poder buscarlas, copiarlas y editarlas. Unos 50 idiomas, en tu propio dispositivo.",
      h1: "Aplicar OCR a un PDF escaneado",
      lead: "Reconoce las palabras de páginas escaneadas y fotos de documentos.",
      cta: "Elegir un PDF escaneado",
      steps: [
        { title: "Abre tu escaneo", body: "Selecciona el PDF, o una foto, que se convierte en PDF." },
        { title: "Reconoce", body: "Pulsa Reconocer; las palabras se leen en tu dispositivo, usando su chip gráfico cuando es posible." },
        { title: "Edita o convierte", body: "Haz clic en cualquier palabra para editarla, o convierte el documento a Word, Excel o texto." },
      ],
      about: [
        "Una página escaneada es una imagen de un texto: no se puede buscar, copiar ni editar. El OCR, el reconocimiento óptico de caracteres, encuentra las palabras en la imagen y las añade a la página como texto. OnePDF ejecuta los modelos de reconocimiento de PaddleOCR en tu navegador, en tu propio dispositivo, en unos 50 idiomas, entre ellos inglés, chino, japonés, francés, español, alemán y portugués.",
        "Una vez reconocidas, las palabras se pueden buscar y copiar, editar como cualquier otro texto y convertir con PDF a Word, Excel o texto. Las fotos de documentos también funcionan: una imagen se abre primero como PDF.",
      ],
      features: [
        { title: "Reconocimiento moderno", body: "Los modelos PP-OCRv6 de PaddleOCR, que leen inglés, la mayoría de los idiomas europeos, chino y japonés." },
        { title: "Edita el propio escaneo", body: "Las palabras reconocidas se pueden reescribir sobre la página escaneada, conservando el papel de fondo." },
        { title: "Privado", body: "El reconocimiento funciona en tu navegador; el escaneo nunca se sube a un servicio de OCR." },
      ],
      faq: [
        { q: "¿Qué idiomas admite el OCR?", a: "Unos 50: inglés, chino, japonés y decenas de idiomas de escritura latina como francés, español, alemán y portugués. Se eligen por ti los modelos adecuados a los idiomas de tu navegador. Las letras con punto debajo, como en yoruba, aún no se reconocen." },
        { q: "¿El OCR funciona en un servidor?", a: "No. Los modelos de reconocimiento funcionan en tu navegador, en tu propio dispositivo: el reconocimiento de texto nunca usa un servidor, hayas iniciado sesión o no." },
        { q: "¿Puedo convertir un escaneo a Word tras el OCR?", a: "Sí. Una vez reconocidas las palabras, PDF a Word, Excel y texto las usan." },
      ],
    },
  },
};
