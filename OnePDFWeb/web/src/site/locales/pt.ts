/**
 * What the Portuguese (Brazil) pages say: the home page, every tool's page
 * and the FAQ (pages.ts, `SiteText`). The same claims as the English pages,
 * no more. `[[…]]` is price wording (site.ts, `priced`). Você, as the app
 * speaks.
 */

import type { SiteText } from "../pages";

/** "Is my file uploaded?", the same words for every tool, as in English (pages.ts, `uploadAnswer`). */
const upload =
  "Só se você entrar na sua conta. Sem login, o OnePDF abre seu arquivo dentro do navegador, no seu próprio dispositivo, e ele não é enviado a nenhum servidor. Com login em uma conta TensorActivity, os arquivos que você abre também são salvos na sua conta, criptografados, para estarem em todos os dispositivos em que você entrar.";

export const text: SiteText = {
  home: {
    title: "OnePDF – Editor e conversor de PDF[[ grátis]], sem upload",
    description:
      "Edite, converta, junte, comprima, assine e faça OCR em PDFs[[ grátis]] no navegador. PDF para Word, Excel e PowerPoint e vice-versa, sem enviar arquivos.",
    h1: "Editor e conversor de PDF[[ grátis]] que funciona no seu dispositivo",
    lead: "Edite o texto de um PDF, converta para Word, Excel e PowerPoint e a partir deles, junte, divida, comprima, assine, tarje e reconheça digitalizações. Tudo funciona no navegador, no seu computador ou celular, sem instalar nada e sem cadastro.",
    reasons: [
      {
        title: "Seus arquivos ficam com você",
        body: "O mecanismo do OnePDF funciona dentro do seu navegador, então o PDF é aberto, editado e salvo no seu próprio dispositivo. Sem login, nada é enviado a nenhum servidor: seguro para contratos, extratos bancários, laudos médicos e tudo o que você não entregaria a um site.",
      },
      {
        title: "Edite o texto que já está lá",
        body: "Clique em um parágrafo para reescrevê-lo com a fonte, o tamanho e a cor do próprio documento, ou arraste-o para outro lugar da página. As palavras mudam de verdade: não é uma caixa branca colada por cima.",
      },
      {
        title: "Conversões que continuam editáveis",
        body: "PDF para Word gera parágrafos de verdade, PDF para Excel gera números reais em linhas e colunas, e PDF para PowerPoint gera caixas de texto que você pode mover. Word, Excel, PowerPoint, imagens e texto viram PDF com a mesma facilidade.",
      },
      {
        title: "Digitalizações viram texto",
        body: "O reconhecimento de texto em cerca de 50 idiomas também roda no seu dispositivo, então uma página digitalizada ou fotografada vira texto que você pode buscar, copiar, editar e converter.",
      },
      {
        title: "Uma tarja que remove de verdade",
        body: "Tarjar apaga do arquivo as palavras e as imagens sob cada caixa e o reconstrói, então o que você cobriu não pode ser copiado, buscado nem recuperado de uma versão anterior.",
      },
      {
        title: "Funciona em qualquer lugar e não acrescenta nada",
        body: "Qualquer navegador moderno no Windows, Mac, Linux, ChromeOS, Android ou iPhone. Nenhuma marca d’água é adicionada aos seus arquivos e, depois de carregado, o OnePDF abre de novo sem conexão.",
      },
    ],
  },
  categories: {
    "Convert from PDF": "Converter de PDF",
    "Convert to PDF": "Converter para PDF",
    "Edit & sign": "Editar e assinar",
    Organize: "Organizar",
    "Security & scans": "Segurança e digitalizações",
  },
  faq: {
    name: "Perguntas frequentes",
    title: "Perguntas frequentes sobre o OnePDF | OnePDF",
    description:
      "Respostas sobre o OnePDF e cada ferramenta: envio de arquivos e privacidade, editar o texto de um PDF, converter, juntar, comprimir, assinar e OCR.",
    h1: "Perguntas frequentes",
    about: "Sobre o OnePDF",
    free: {
      q: "O OnePDF é grátis?",
      a: "Sim. Todas as ferramentas deste site funcionam no seu navegador sem conta e sem cadastro, e nada é cobrado.",
    },
    general: [
      {
        q: "Meus arquivos são enviados para um servidor?",
        a: "Não. O OnePDF funciona dentro do seu navegador, então seus arquivos são abertos, editados e convertidos no seu próprio dispositivo. Uma cópia de cada arquivo que você abre fica neste navegador para você reabri-lo em Recentes; você pode removê-la quando quiser.",
      },
      {
        q: "Posso editar o texto que já existe em um PDF?",
        a: "Sim. Clique em qualquer parágrafo para reescrevê-lo com a fonte do próprio documento, ou arraste-o para movê-lo. Para editar uma página digitalizada, faça o OCR antes.",
      },
      {
        q: "Quais formatos o OnePDF converte?",
        a: "PDF para Word (.docx), Excel (.xlsx), PowerPoint (.pptx), JPG, PNG, texto simples e Markdown, e Word, Excel (.xlsx, .xls, .ods), PowerPoint, JPG, PNG, texto e Markdown para PDF.",
      },
    ],
  },
  tools: {
    "pdf-to-word": {
      name: "PDF para Word",
      action: "converter PDF para Word",
      title: "PDF para Word[[ grátis]] – Converta em DOCX editável | OnePDF",
      description:
        "Converta PDF em um documento do Word editável[[ grátis]]. Mantém fontes, tamanhos, cores e layout, e põe em tabelas o texto lado a lado. Sem upload e sem cadastro.",
      h1: "Converter PDF para Word",
      lead: "Transforme um PDF em um .docx que você pode editar no Word, Google Docs ou LibreOffice.",
      cta: "Escolher um PDF",
      steps: [
        { title: "Escolha seu PDF", body: "Selecione-o ou solte-o em qualquer lugar desta página. Ele abre no seu navegador." },
        { title: "Converta para Word", body: "O Word já está selecionado no painel Converter. Clique em Converter." },
        { title: "Salve o .docx", body: "O arquivo do Word é salvo no seu dispositivo, pronto para abrir e editar." },
      ],
      about: [
        "Um PDF não lembra como foi escrito. Ele registra apenas onde cada trecho de texto foi desenhado na página: não há parágrafos, colunas nem estilos. Para entregar um documento do Word com que você possa trabalhar, o OnePDF transforma essas posições de volta em parágrafos, identifica a fonte, o tamanho e a cor de cada trecho de texto e grava cada página como uma seção de um .docx do mesmo tamanho da página.",
        "A conversão acontece dentro do seu navegador, então contratos, currículos e extratos são convertidos sem ir para lugar nenhum. Uma página digitalizada não tem texto para ler até ser reconhecida: faça o OCR antes e as palavras serão convertidas como qualquer outra.",
      ],
      features: [
        { title: "Formatação mantida", body: "Cada parágrafo mantém fonte, tamanho, cor, negrito, itálico, sublinhado e alinhamento, e fica onde estava na página." },
        { title: "Uma seção por página", body: "Cada página vira uma seção do Word com o tamanho da própria página, então páginas A4, Carta e em paisagem continuam como eram." },
        { title: "Colunas e tabelas lado a lado", body: "O texto que estava lado a lado (duas colunas, células de tabela, um rótulo ao lado do valor) vai para uma tabela sem bordas e continua editável." },
        { title: "Digitalizações também", body: "Faça OCR em um PDF digitalizado antes e as palavras reconhecidas viram texto editável de verdade." },
      ],
      faq: [
        { q: "O arquivo do Word é editável?", a: "Sim. O texto sai como parágrafos reais do Word, não como imagens de texto, então você pode reescrever, mudar o estilo e redistribuir." },
        { q: "Vai ficar exatamente igual ao PDF?", a: "Bem próximo. Um PDF registra onde cada linha foi desenhada, não como o documento foi montado, então o layout é reconstruído a partir da página. O Word substitui as fontes que você não tem por outras parecidas, e linhas e formas desenhadas são omitidas; o conversor avisa quando omite algo." },
        { q: "Posso converter um PDF digitalizado para Word?", a: "Sim. Abra-o, faça o OCR pela lista de ferramentas para reconhecer as palavras e depois converta. Sem OCR, uma página digitalizada vira uma imagem." },
        { q: "Meu PDF é enviado?", a: upload },
        { q: "Funciona com Google Docs e LibreOffice?", a: "Sim. O resultado é um arquivo .docx padrão, que Word, Google Docs, Pages e LibreOffice abrem." },
      ],
    },
    "pdf-to-excel": {
      name: "PDF para Excel",
      action: "converter PDF para Excel",
      title: "PDF para Excel[[ grátis]] – Tabelas para XLSX | OnePDF",
      description:
        "Converta tabelas de PDF em planilha do Excel[[ grátis]]. As palavras vão para linhas e colunas e os números continuam números que você pode somar. Sem upload.",
      h1: "Converter PDF para Excel",
      lead: "Tire as tabelas de um PDF e leve-as para uma pasta de trabalho .xlsx: cada página, uma planilha; cada número, um número de verdade.",
      cta: "Escolher um PDF",
      steps: [
        { title: "Escolha seu PDF", body: "Um extrato, uma nota fiscal, um relatório com tabelas: selecione-o ou solte-o aqui." },
        { title: "Converta para Excel", body: "O Excel está selecionado no painel Converter. Clique em Converter." },
        { title: "Abra a pasta de trabalho", body: "Cada página é uma planilha, com as palavras nas linhas e colunas onde estavam." },
      ],
      about: [
        "Uma tabela em um PDF é só um conjunto de palavras dispostas em grade; o arquivo não sabe que elas formam uma tabela. O OnePDF olha onde cada palavra está, transforma os espaços verticais da página em colunas e as linhas em linhas, e grava cada página em uma planilha própria de uma pasta .xlsx.",
        "Valores como 1.234,50, (12) e 45% viram números reais com a formatação da página, então você pode somar e ordenar na hora, enquanto códigos como 007 continuam texto. Extratos bancários e notas fiscais ficam no seu dispositivo o tempo todo: nada é enviado para converter.",
      ],
      features: [
        { title: "Linhas e colunas da página", body: "As palavras vão para linhas conforme a linha em que estão e para colunas conforme a posição na página, então uma tabela continua sendo uma tabela." },
        { title: "Números que dá para somar", body: "1.234,50, (12) e 45% viram os números que são, com a formatação da página, então as fórmulas funcionam na hora." },
        { title: "Cabeçalhos em negrito mantidos", body: "O texto em negrito na página fica em negrito na célula." },
      ],
      faq: [
        { q: "Ele encontra as tabelas automaticamente?", a: "Sim. Ele olha onde cada palavra está: os espaços verticais da página viram colunas e as linhas viram linhas. O texto fora das tabelas também vem, uma linha por linha." },
        { q: "Os números viram números de verdade?", a: "Sim, quando são lidos como números. Um código com zero à esquerda, como 007, continua texto para não ser alterado, e um valor com símbolo de moeda fica como está." },
        { q: "Dá para converter um extrato bancário digitalizado?", a: "Faça o OCR antes para reconhecer as palavras e depois converta para Excel." },
        { q: "Meu PDF é enviado?", a: upload },
      ],
    },
    "pdf-to-powerpoint": {
      name: "PDF para PowerPoint",
      action: "converter PDF para PowerPoint",
      title: "PDF para PowerPoint[[ grátis]] – Slides PPTX editáveis | OnePDF",
      description:
        "Converta PDF para PowerPoint[[ grátis]]: cada página vira um slide com caixas de texto, imagens e formas editáveis onde estavam. Privado: nada é enviado.",
      h1: "Converter PDF para PowerPoint",
      lead: "Transforme cada página do PDF em um slide do PowerPoint cujo texto, imagens e caixas você ainda pode mover e editar.",
      cta: "Escolher um PDF",
      steps: [
        { title: "Escolha seu PDF", body: "Uma apresentação que mandaram em PDF, um folheto, um pôster: selecione-o ou solte-o." },
        { title: "Converta para PowerPoint", body: "O PowerPoint está selecionado no painel Converter. Clique em Converter." },
        { title: "Edite seus slides", body: "Abra o .pptx no PowerPoint, Keynote ou Google Slides e mude o que quiser." },
      ],
      about: [
        "Alguém manda uma apresentação em PDF e você precisa mudar um slide. O OnePDF reconstrói cada página como um slide do PowerPoint: cada parágrafo vira uma caixa de texto com fonte, tamanho e cor próprios, fotos e logotipos vão como as imagens originais, e retângulos preenchidos e linhas retas viram formas que você pode recolorir.",
        "Curvas e desenhos à mão livre são omitidos, e o conversor avisa, em vez de o slide inteiro virar uma imagem. Abra o .pptx no PowerPoint, Keynote ou Google Slides e edite como sempre.",
      ],
      features: [
        { title: "Caixas de texto onde estava o texto", body: "Cada parágrafo vira uma caixa de texto no seu lugar no slide, com fonte, tamanho e cor próprios." },
        { title: "Imagens continuam imagens", body: "Fotos e logotipos vão como as imagens originais, não como capturas da página." },
        { title: "Caixas e linhas como formas", body: "Retângulos preenchidos e linhas retas viram formas do PowerPoint que você pode recolorir e redimensionar." },
      ],
      faq: [
        { q: "Posso editar os slides?", a: "Sim. O texto fica em caixas de texto de verdade e as imagens são imagens de verdade, então tudo pode ser movido, ter o estilo mudado e ser reescrito." },
        { q: "O que acontece com páginas de tamanhos diferentes?", a: "Uma apresentação tem um só tamanho de slide, então páginas de outro tamanho são ajustadas e centralizadas. O conversor avisa quando faz isso." },
        { q: "Os desenhos curvos são mantidos?", a: "Retângulos e linhas retas, sim. Curvas e desenhos à mão livre são omitidos, e o conversor avisa quando isso acontece." },
        { q: "Meu PDF é enviado?", a: upload },
      ],
    },
    "pdf-to-jpg": {
      name: "PDF para JPG",
      action: "converter PDF para JPG",
      title: "PDF para JPG[[ grátis]] – Salve páginas como imagens | OnePDF",
      description:
        "Converta páginas de PDF em imagens JPG[[ grátis]], uma por página a 144 dpi. Funciona no navegador; seu PDF nunca é enviado para lugar nenhum.",
      h1: "Converter PDF para JPG",
      lead: "Salve as páginas de um PDF como imagens JPG: todas, ou só a que você precisa.",
      cta: "Escolher um PDF",
      steps: [
        { title: "Escolha seu PDF", body: "Selecione o arquivo ou solte-o nesta página." },
        { title: "Escolha as páginas", body: "Todas, ou só a que está na tela. JPG já está selecionado." },
        { title: "Salve as imagens", body: "Escolha uma pasta e cada página é salva como um .jpg próprio." },
      ],
      about: [
        "Cada página é desenhada a 144 pontos por polegada, o dobro do tamanho em que aparece na tela a 100%, e salva como JPG: uma página A4 fica com cerca de 1190 × 1684 pixels. É nítido o bastante para slides, documentos e mensagens, e leve o bastante para enviar.",
        "Salve todas as páginas em uma pasta, numeradas em ordem, ou só a página que você está vendo. Para texto, gráficos e desenhos de linhas que precisam ficar perfeitamente nítidos, escolha PNG no mesmo painel.",
      ],
      features: [
        { title: "Nítido a 144 dpi", body: "O dobro da resolução da tela: claro em celulares e documentos, leve para enviar." },
        { title: "Todas as páginas ou uma", body: "Salve um documento inteiro em uma pasta, ou só a página que está vendo." },
        { title: "Precisa de transparência ou texto mais nítido?", body: "Escolha PNG no mesmo painel: sem perda, e melhor para texto e diagramas." },
      ],
      faq: [
        { q: "Qual é a resolução das imagens?", a: "144 pontos por polegada, então uma página A4 fica com cerca de 1190 × 1684 pixels." },
        { q: "JPG ou PNG?", a: "JPG gera arquivos menores e é bom para fotos e digitalizações. PNG não perde qualidade e mantém texto e desenhos perfeitamente nítidos. Os dois estão no painel Converter." },
        { q: "Meu PDF é enviado?", a: upload },
      ],
    },
    "pdf-to-png": {
      name: "PDF para PNG",
      action: "converter PDF para PNG",
      title: "PDF para PNG[[ grátis]] – Imagens nítidas sem perda | OnePDF",
      description:
        "Converta páginas de PDF em imagens PNG sem perda[[ grátis]]. Texto e desenhos continuam nítidos. Funciona no navegador, então seu PDF nunca é enviado.",
      h1: "Converter PDF para PNG",
      lead: "Salve páginas de PDF como imagens PNG sem perda: a escolha certa para texto, gráficos e diagramas.",
      cta: "Escolher um PDF",
      steps: [
        { title: "Escolha seu PDF", body: "Selecione-o ou solte-o em qualquer lugar desta página." },
        { title: "Escolha as páginas", body: "Todas, ou a que está na tela. PNG já está selecionado." },
        { title: "Salve as imagens", body: "Cada página é salva como um arquivo .png próprio." },
      ],
      about: [
        "PNG não tem perda: letras, linhas e cores chapadas saem exatamente como foram desenhadas, sem o borrão que a compressão JPG cria nas bordas. Por isso é o formato certo para páginas de texto, gráficos, diagramas e capturas que você vai colocar em uma apresentação, uma wiki ou uma ferramenta de design.",
        "As páginas são desenhadas a 144 pontos por polegada e salvas, uma por arquivo, na pasta que você escolher. O OnePDF lê e desenha seu PDF no navegador, então ele nunca é enviado.",
      ],
      features: [
        { title: "Sem perda", body: "Nenhum artefato de compressão em volta de letras ou linhas, por mais que você amplie." },
        { title: "Feito para slides e documentos", body: "Coloque uma página direto em uma apresentação, uma wiki ou uma ferramenta de design." },
        { title: "O documento inteiro de uma vez", body: "Salve todas as páginas na pasta que você escolher, numeradas em ordem." },
      ],
      faq: [
        { q: "Por que PNG em vez de JPG?", a: "PNG mantém texto, gráficos e desenhos de linhas perfeitamente nítidos. Arquivos JPG são menores e melhores para fotografias." },
        { q: "De que tamanho são as imagens?", a: "As páginas são desenhadas a 144 pontos por polegada, o dobro do tamanho em que aparecem na tela a 100%." },
        { q: "Meu PDF é enviado?", a: upload },
      ],
    },
    "pdf-to-text": {
      name: "PDF para texto",
      action: "converter PDF para texto ou Markdown",
      title: "PDF para texto[[ grátis]] – Extraia texto ou Markdown | OnePDF",
      description:
        "Extraia o texto de um PDF como texto simples ou Markdown[[ grátis]], na ordem de leitura e com colunas. Digitalizações funcionam após o OCR. Sem upload.",
      h1: "Converter PDF para texto ou Markdown",
      lead: "Tire as palavras de um PDF na ordem em que são lidas: como texto simples, ou como Markdown com títulos e listas.",
      cta: "Escolher um PDF",
      steps: [
        { title: "Escolha seu PDF", body: "Selecione-o ou solte-o nesta página." },
        { title: "Texto ou Markdown", body: "Texto simples está selecionado; mude para Markdown para manter títulos, negrito, listas e tabelas." },
        { title: "Salve o arquivo", body: "Um arquivo .txt ou .md é salvo no seu dispositivo." },
      ],
      about: [
        "Ao copiar texto de um PDF, muitas vezes as linhas de duas colunas saem misturadas, porque um PDF guarda o texto na ordem em que foi desenhado, não na ordem de leitura. O OnePDF descobre primeiro a ordem de leitura: colunas uma de cada vez, blocos lado a lado mantidos juntos.",
        "Salve como texto simples, ou como Markdown que mantém títulos (identificados pelo texto maior que o corpo), negrito, itálico, listas e tabelas simples. É um jeito rápido de levar um documento para um app de notas, uma wiki ou um prompt.",
      ],
      features: [
        { title: "Ordem de leitura, não de desenho", body: "As colunas são lidas uma de cada vez e os blocos lado a lado ficam juntos, então os parágrafos não se misturam." },
        { title: "Markdown que mantém a estrutura", body: "Os títulos vêm do texto maior que o corpo, e negrito, itálico, listas e tabelas simples são mantidos." },
        { title: "Páginas digitalizadas também", body: "Faça o OCR antes e as palavras reconhecidas são incluídas." },
      ],
      faq: [
        { q: "Funciona com PDFs digitalizados?", a: "Sim, depois que a digitalização for reconhecida com OCR. Sem OCR, uma página digitalizada não tem texto para extrair, e o conversor diz quais páginas são essas." },
        { q: "O que o Markdown mantém?", a: "Títulos, negrito e itálico, listas com marcadores e numeradas, e texto lado a lado como tabelas. Fontes, cores e posições não fazem parte do Markdown." },
        { q: "Meu PDF é enviado?", a: upload },
      ],
    },
    "word-to-pdf": {
      name: "Word para PDF",
      action: "converter Word para PDF",
      title: "Word para PDF[[ grátis]] – Converta DOCX em PDF | OnePDF",
      description:
        "Converta documentos do Word em PDF[[ grátis]]: títulos, listas, tabelas, imagens e tamanhos de página mantidos, em qualquer idioma. No navegador, sem upload.",
      h1: "Converter Word para PDF",
      lead: "Transforme um .docx em um PDF que fica igual em qualquer dispositivo, com estilos, listas, tabelas e imagens.",
      cta: "Escolher um arquivo do Word",
      steps: [
        { title: "Escolha seu .docx", body: "Selecione o documento do Word ou solte-o aqui." },
        { title: "Ele vira PDF", body: "O documento é diagramado página por página e abre como um PDF que você pode conferir." },
        { title: "Salve", body: "Clique em Salvar para ficar com o PDF, ou edite-o antes com qualquer ferramenta." },
      ],
      about: [
        "O OnePDF diagrama um .docx página por página no seu navegador seguindo os estilos do próprio documento: títulos, fontes, tamanhos, cores, marcadores e numeração, tabelas com células mescladas e sombreamento, e imagens onde estavam. Texto em qualquer escrita é composto corretamente, incluindo árabe, hebraico, hindi e chinês.",
        "Se uma fonte usada pelo documento não estiver no seu dispositivo, a mais parecida do mesmo tipo é usada e você fica sabendo qual. Cabeçalhos e rodapés ainda não são incluídos, e o conversor avisa quando um documento os tem. O PDF abre no editor, então você pode conferir, assinar ou juntar com outros arquivos antes de salvar.",
      ],
      features: [
        { title: "Estilos e listas", body: "Títulos, fontes, tamanhos, cores, marcadores e listas numeradas seguem os estilos do próprio documento." },
        { title: "Tabelas e imagens", body: "As tabelas mantêm colunas, células mescladas e sombreamento; imagens JPEG e PNG ficam onde estavam." },
        { title: "Qualquer escrita", body: "Árabe, hebraico, hindi, chinês, iorubá: texto em qualquer idioma é composto e desenhado corretamente." },
      ],
      faq: [
        { q: "Quais arquivos do Word posso converter?", a: "Qualquer .docx, o formato que o Word usa desde 2007. Para um .doc antigo, abra-o no Word, salve como .docx e converta." },
        { q: "Minhas fontes serão mantidas?", a: "As fontes do documento são usadas quando este dispositivo as tem. Caso contrário, é usada a mais parecida do mesmo tipo (com serifa, sem serifa ou monoespaçada), e o conversor diz quais fontes foram substituídas." },
        { q: "Cabeçalhos e rodapés são incluídos?", a: "Ainda não. Texto, tabelas, listas e imagens são; o conversor avisa quando um documento tem cabeçalhos ou rodapés que ficaram de fora." },
        { q: "Meu documento é enviado?", a: upload },
      ],
    },
    "excel-to-pdf": {
      name: "Excel para PDF",
      action: "converter Excel para PDF",
      title: "Excel para PDF[[ grátis]] – Converta XLSX em PDF | OnePDF",
      description:
        "Converta planilhas do Excel em PDF[[ grátis]]: .xlsx, .xls e .ods. Cada planilha impressa como uma grade limpa que cabe na página. Nada é enviado.",
      h1: "Converter Excel para PDF",
      lead: "Imprima uma pasta de trabalho em PDF: cada planilha como uma grade organizada, em paisagem ou ajustada quando é larga.",
      cta: "Escolher uma planilha",
      steps: [
        { title: "Escolha sua planilha", body: "Um arquivo .xlsx, .xlsm, .xls ou OpenDocument .ods." },
        { title: "Ela vira PDF", body: "Cada planilha é impressa por vez, com o nome no topo quando há várias." },
        { title: "Salve", body: "Clique em Salvar para ficar com o PDF." },
      ],
      about: [
        "Uma planilha raramente cabe sozinha em uma página. O OnePDF imprime cada planilha como uma grade limpa, coloca as largas em paisagem ou as ajusta, e continua as muito largas na página seguinte. Números ficam alinhados à direita e texto à esquerda, e texto longo se estende pelas células vazias ao lado, como o Excel mostra.",
        "Ele lê .xlsx, .xlsm e .xlsb, o antigo .xls e o .ods do OpenDocument do LibreOffice. Os valores aparecem como no formato Geral do Excel, com datas como ano-mês-dia; cores de células, bordas e gráficos ainda não são incluídos, e o conversor avisa.",
      ],
      features: [
        { title: "Cabe na página", body: "Planilhas largas vão para paisagem ou são reduzidas; as muito largas continuam as colunas na página seguinte." },
        { title: "Como no Excel", body: "Números à direita, texto à esquerda e texto longo se estendendo pelas células vazias ao lado, como o Excel mostra." },
        { title: "Formatos antigos e abertos", body: ".xls do Excel 97–2003 e .ods do LibreOffice são convertidos tão bem quanto .xlsx." },
      ],
      faq: [
        { q: "Quais formatos de planilha funcionam?", a: ".xlsx, .xlsm, .xlsb, o antigo .xls e o .ods do OpenDocument." },
        { q: "Cores de células e formatos de número são mantidos?", a: "Os valores aparecem como no formato Geral do Excel, e as datas como ano-mês-dia. Cores de células, bordas, fontes e gráficos ainda não são incluídos, e o conversor avisa." },
        { q: "Minha planilha é enviada?", a: upload },
      ],
    },
    "powerpoint-to-pdf": {
      name: "PowerPoint para PDF",
      action: "converter PowerPoint para PDF",
      title: "PowerPoint para PDF[[ grátis]] – Slides PPTX em PDF | OnePDF",
      description:
        "Converta apresentações do PowerPoint em PDF[[ grátis]]: uma página por slide com tema, layout, texto e imagens. Privado, sem upload.",
      h1: "Converter PowerPoint para PDF",
      lead: "Compartilhe uma apresentação como um PDF que qualquer um abre: uma página por slide, com cores do tema, fontes, marcadores e imagens.",
      cta: "Escolher uma apresentação",
      steps: [
        { title: "Escolha seu .pptx", body: "Selecione a apresentação ou solte-a nesta página." },
        { title: "Ela vira PDF", body: "Cada slide visível vira uma página do tamanho do slide." },
        { title: "Salve", body: "Clique em Salvar para ficar com o PDF, ou junte-o antes com outros arquivos." },
      ],
      about: [
        "Um PDF abre igual em qualquer dispositivo, por isso é o jeito seguro de enviar slides. O OnePDF desenha cada slide visível como uma página do tamanho do slide, com cores do tema, fontes, espaços reservados, marcadores, fundos e imagens que vêm do slide, do layout e do mestre, como o PowerPoint desenha.",
        "Retângulos, caixas arredondadas, elipses, setas, linhas e tabelas mantêm preenchimentos e contornos. Slides ocultos são pulados, como quando o PowerPoint imprime. Gráficos e SmartArt ainda não são desenhados, e o conversor diz quantos ficaram de fora.",
      ],
      features: [
        { title: "Temas e layouts", body: "Espaços reservados, estilos de texto, marcadores, cores de fundo e imagens vêm do slide, do layout e do mestre, como o PowerPoint desenha." },
        { title: "Formas e tabelas", body: "Retângulos, caixas arredondadas, elipses, setas, linhas e tabelas são desenhados com preenchimentos e contornos." },
        { title: "Slides ocultos pulados", body: "Os slides que você ocultou ficam de fora, como o PowerPoint faz ao imprimir." },
      ],
      faq: [
        { q: "Animações ou anotações do orador são incluídas?", a: "Não. Um PDF não tem animações, e as anotações do orador não são impressas nos slides." },
        { q: "Os gráficos são convertidos?", a: "Ainda não. Gráficos e diagramas SmartArt ficam de fora, e o conversor diz quantos." },
        { q: "Minha apresentação é enviada?", a: upload },
      ],
    },
    "jpg-to-pdf": {
      name: "JPG para PDF",
      action: "converter JPG para PDF",
      title: "JPG para PDF[[ grátis]] – Transforme fotos em um PDF | OnePDF",
      description:
        "Converta fotos JPG em PDF[[ grátis]]. Várias imagens viram um só PDF, uma por página, na posição certa. Nada sai do seu dispositivo.",
      h1: "Converter JPG para PDF",
      lead: "Coloque fotos, digitalizações e capturas em um só PDF: uma página por imagem, cada uma na posição certa.",
      cta: "Escolher imagens",
      steps: [
        { title: "Escolha suas imagens", body: "Selecione um ou vários arquivos JPG ou PNG, ou solte-os aqui." },
        { title: "Elas viram PDF", body: "Cada imagem é uma página, do tamanho dela e na posição em que a câmera foi segurada." },
        { title: "Salve", body: "Clique em Salvar, ou antes edite, reordene ou comprima." },
      ],
      about: [
        "Você fotografa um recibo, um formulário assinado ou um quadro e tem um JPG, quando pediram um PDF. Escolha uma imagem ou várias e cada uma vira uma página do mesmo PDF, do tamanho da imagem e na posição em que a câmera foi segurada, não como o sensor guardou.",
        "Antes de salvar, você pode reordenar as páginas, adicionar texto, comprimir o arquivo para e-mail ou fazer OCR para que as palavras das fotos possam ser buscadas e copiadas. Suas fotos são lidas pelo navegador e nunca são enviadas.",
      ],
      features: [
        { title: "Na posição certa", body: "Fotos de celular tiradas de lado ficam na posição em que foram tiradas, não como o sensor guardou." },
        { title: "Várias imagens, um PDF", body: "Escolha quantas quiser; cada uma vira uma página, na ordem escolhida." },
        { title: "Edite antes de salvar", body: "Adicione texto, reordene páginas, faça OCR em um documento fotografado ou comprima para e-mail." },
      ],
      faq: [
        { q: "Posso juntar várias imagens em um só PDF?", a: "Sim. Selecione todas de uma vez e cada uma vira uma página do mesmo PDF." },
        { q: "Posso tornar pesquisáveis as palavras de uma foto?", a: "Sim. Depois de converter, faça o OCR pela lista de ferramentas para reconhecer o texto." },
        { q: "Minhas fotos são enviadas?", a: upload },
      ],
    },
    "png-to-pdf": {
      name: "PNG para PDF",
      action: "converter PNG para PDF",
      title: "PNG para PDF[[ grátis]] – Converta imagens em PDF | OnePDF",
      description:
        "Converta imagens PNG em PDF[[ grátis]], com transparência e tudo. Junte várias em um só documento. Funciona no navegador, sem upload.",
      h1: "Converter PNG para PDF",
      lead: "Crie um PDF com capturas de tela, diagramas e outras imagens PNG: uma página cada, pixel por pixel.",
      cta: "Escolher imagens",
      steps: [
        { title: "Escolha suas imagens", body: "Selecione um ou mais arquivos PNG (ou JPG)." },
        { title: "Elas viram PDF", body: "Cada imagem é uma página do próprio tamanho." },
        { title: "Salve", body: "Clique em Salvar para ficar com o PDF." },
      ],
      about: [
        "As imagens PNG entram no PDF pixel por pixel: nada é recomprimido, então capturas e diagramas continuam exatamente tão nítidos quanto eram, e áreas transparentes continuam transparentes na página.",
        "Escolha várias imagens, PNG e JPG juntas, e cada uma vira uma página do próprio tamanho em um só documento. Se o resultado ficar maior do que você precisa, o Comprimir PDF pode reduzi-lo depois.",
      ],
      features: [
        { title: "Sem perda", body: "Os pixels PNG são incorporados como estão, sem recompressão." },
        { title: "Transparência mantida", body: "Áreas transparentes continuam transparentes na página." },
        { title: "De capturas a documentos", body: "Transforme um conjunto de capturas em um PDF para enviar ou imprimir." },
      ],
      faq: [
        { q: "A qualidade da imagem diminui?", a: "Não. As imagens PNG são incorporadas sem recompressão. Use Comprimir depois se quiser um arquivo menor." },
        { q: "Posso misturar PNG e JPG?", a: "Sim. Escolha os dois tipos juntos e cada um vira uma página." },
        { q: "Minhas imagens são enviadas?", a: upload },
      ],
    },
    "text-to-pdf": {
      name: "Texto para PDF",
      action: "converter texto ou Markdown para PDF",
      title: "Texto para PDF[[ grátis]] – TXT e Markdown para PDF | OnePDF",
      description:
        "Converta um arquivo .txt ou Markdown em PDF[[ grátis]]. Títulos, negrito, itálico e listas do Markdown são compostos como devem. Sem upload.",
      h1: "Converter texto ou Markdown para PDF",
      lead: "Transforme um arquivo de texto simples ou Markdown em um PDF limpo e paginado.",
      cta: "Escolher um arquivo de texto",
      steps: [
        { title: "Escolha seu arquivo", body: "Um arquivo .txt, .md ou .markdown." },
        { title: "Ele vira PDF", body: "Títulos, ênfases e listas do Markdown são diagramados; o texto simples mantém suas linhas." },
        { title: "Salve", body: "Clique em Salvar para ficar com o PDF." },
      ],
      about: [
        "Um arquivo .txt mantém as linhas como estão, em páginas limpas com margens regulares que quebram onde devem. Um arquivo Markdown é diagramado: títulos viram títulos, ênfases viram negrito e itálico, e listas viram listas, em vez de mostrar os símbolos que você digitou.",
        "Cada parágrafo do PDF é texto de verdade, então pode ser buscado e copiado, e reescrito ou reestilizado depois com o Editar PDF.",
      ],
      features: [
        { title: "Formatação Markdown", body: "Títulos, negrito, itálico e listas são diagramados, não mostrados como símbolos." },
        { title: "Páginas que fluem", body: "Arquivos longos se dividem em páginas com margens regulares." },
        { title: "Editável depois", body: "Cada parágrafo do PDF pode ser reescrito ou reestilizado depois com o Editar PDF." },
      ],
      faq: [
        { q: "Funciona com Markdown?", a: "Sim. Títulos, negrito, itálico e listas em arquivos .md e .markdown são diagramados." },
        { q: "Meu arquivo é enviado?", a: upload },
      ],
    },
    "create-pdf": {
      name: "Criar PDF",
      action: "criar um PDF do zero",
      title: "Criar PDF online[[ grátis]] – Escreva um PDF novo | OnePDF",
      description:
        "Escreva um PDF novo do zero no navegador[[, grátis]]: títulos, listas, tabelas, links e imagens em páginas A4 ou Carta. Ou comece com páginas em branco.",
      h1: "Criar um PDF do zero",
      lead: "Escreva um documento e transforme-o em PDF, ou comece com páginas em branco e coloque nelas o que quiser.",
      cta: "Começar a escrever",
      steps: [
        { title: "Escreva", body: "Digite seu documento: títulos, negrito e cores, listas, tabelas, links e imagens, no tamanho de papel que escolher." },
        { title: "Crie o PDF", body: "Clique em Criar PDF. As páginas são diagramadas e o PDF abre no editor, onde todas as outras ferramentas funcionam." },
        { title: "Salve", body: "Salve o PDF, ou baixe o que você escreveu como documento do Word para continuar editando depois." },
      ],
      about: [
        "Nem todo PDF começa como outro arquivo. Escreva um aqui como em um editor de texto: títulos, negrito e cores, listas, tabelas, links e imagens, em papel A4, Carta, Ofício ou A5, em retrato ou paisagem, com as margens que escolher. Clique em Criar PDF e as páginas são diagramadas no seu navegador.",
        "O PDF abre no editor, onde todas as outras ferramentas funcionam, e o que você escreveu também pode ser baixado como documento do Word para continuar editando. Ou comece com páginas em branco e coloque texto, imagens, formas e assinaturas onde quiser. Seu rascunho fica guardado neste navegador enquanto você escreve, então recarregar a página não o perde.",
      ],
      features: [
        { title: "Um documento de verdade, não uma imagem", body: "O texto do PDF é texto de verdade: pode ser buscado, copiado e editado de novo." },
        { title: "Papel e margens", body: "A4, Carta, Ofício ou A5, em retrato ou paisagem, com as margens que quiser." },
        { title: "Páginas em branco também", body: "Comece com quantas páginas vazias precisar e adicione texto, imagens, formas e assinaturas com as ferramentas do editor." },
        { title: "Também como Word", body: "O que você escreve pode ser baixado como .docx, para abrir no Word, Google Docs ou LibreOffice." },
      ],
      faq: [
        { q: "Posso criar um PDF sem o Word?", a: "Sim. Escreva aqui e clique em Criar PDF: o OnePDF diagrama as páginas no seu navegador. Não precisa de mais nada." },
        { q: "Posso adicionar imagens e tabelas?", a: "Sim. Insira uma imagem do seu dispositivo, ou uma tabela com quantas linhas e colunas precisar. As duas ficam no PDF." },
        { q: "Posso começar com um PDF em branco?", a: "Sim. Escolha Páginas em branco, quantas e de que tamanho, e o PDF vazio abre no editor para você adicionar texto, imagens, formas ou uma assinatura." },
        { q: "O que eu escrevo é enviado?", a: upload },
      ],
    },
    "edit-pdf": {
      name: "Editar PDF",
      action: "editar o texto de um PDF",
      title: "Editar PDF online[[ grátis]] – Mude o texto de qualquer PDF | OnePDF",
      description:
        "Edite o texto de qualquer PDF no navegador[[, grátis]]. Reescreva com as fontes do documento, mova parágrafos, adicione texto e imagens. Sem upload.",
      h1: "Editar o texto de um PDF online",
      lead: "Clique em qualquer parágrafo e reescreva.",
      cta: "Escolher um PDF para editar",
      steps: [
        { title: "Abra seu PDF", body: "Selecione-o ou solte-o em qualquer lugar desta página." },
        { title: "Clique e digite", body: "Clique em um parágrafo para reescrevê-lo; arraste para movê-lo. Mude fonte, tamanho, cor e alinhamento no painel lateral." },
        { title: "Salve", body: "Salvar grava suas alterações no arquivo do seu dispositivo." },
      ],
      about: [
        "Muitos editores de PDF só deixam você adicionar texto por cima da página, ou cobrir as palavras antigas com uma caixa branca e digitar em cima. O OnePDF muda as próprias palavras: clique em um parágrafo e reescreva com a fonte que o documento já usa, com peso, inclinação, espaçamento e sublinhado, para que a edição não apareça. Arraste um parágrafo para movê-lo.",
        "Fonte, tamanho, cor, negrito, itálico, alinhamento, espaçamento entre linhas e entre letras podem ser mudados em qualquer trecho de texto, e caracteres que a fonte do documento não tem, como um símbolo de moeda ou outra escrita, são desenhados com uma fonte que os tem, incorporada para você. Páginas digitalizadas podem ser editadas após o OCR. O PDF é editado no seu dispositivo.",
      ],
      features: [
        { title: "Com as fontes do próprio documento", body: "O texto reescrito usa a fonte que o PDF já tem, com peso, inclinação, espaçamento e sublinhado, para que a edição não apareça." },
        { title: "Tudo o que um editor de texto tem", body: "Fonte, tamanho, negrito, itálico, sublinhado, cor, alinhamento, espaçamento entre linhas e entre letras, e maiúsculas, em qualquer trecho de texto." },
        { title: "Qualquer idioma", body: "Digite o símbolo do naira, acentos do iorubá, árabe ou hindi: uma fonte com esses caracteres é encontrada e incorporada para você." },
        { title: "Edite documentos digitalizados", body: "Faça OCR em uma digitalização e as palavras viram texto editável na página." },
      ],
      faq: [
        { q: "Posso editar o texto que já existe no PDF, e não só adicionar texto novo?", a: "Sim. Clique em qualquer parágrafo para reescrevê-lo onde está, e arraste-o para movê-lo." },
        { q: "Minhas edições vão combinar com o resto do documento?", a: "Sim. As palavras novas usam a fonte incorporada do documento, com tamanho, peso, cor e espaçamento." },
        { q: "Posso editar um PDF digitalizado?", a: "Sim. Faça o OCR pela lista de ferramentas; as palavras reconhecidas podem ser editadas como qualquer outro texto." },
        { q: "Meu PDF é enviado?", a: upload },
        { q: "Preciso de uma conta?", a: "Não. Abra um arquivo e comece a editar: nenhuma ferramenta precisa de conta. Entre com uma conta TensorActivity se quiser que seus arquivos fiquem guardados para você, em todos os dispositivos em que entrar." },
      ],
    },
    "add-text-to-pdf": {
      name: "Adicionar texto ao PDF",
      action: "adicionar texto a um PDF",
      title: "Adicionar texto ao PDF[[ grátis]] – Escreva em qualquer lugar | OnePDF",
      description:
        "Escreva em um PDF[[ grátis]]: adicione texto em qualquer lugar da página com a fonte, o tamanho e a cor que quiser, e salve. No navegador, sem upload.",
      h1: "Adicionar texto a um PDF",
      lead: "Digite palavras novas em qualquer lugar da página: preencha um espaço, legende um desenho, adicione uma nota a um formulário.",
      cta: "Escolher um PDF",
      steps: [
        { title: "Abra seu PDF", body: "Selecione-o ou solte-o nesta página." },
        { title: "Digite suas palavras", body: "Digite no painel lateral e arraste uma caixa na página onde elas devem ficar." },
        { title: "Salve", body: "Salvar grava o texto no PDF." },
      ],
      about: [
        "Às vezes você precisa escrever em um PDF em vez de mudá-lo: preencher um espaço em um formulário sem campos, legendar um desenho, adicionar uma data ou uma nota. Digite suas palavras no painel lateral, arraste uma caixa na página onde elas devem ficar e escolha fonte, tamanho e cor.",
        "As palavras são adicionadas como texto de verdade, então podem ser buscadas e copiadas, e você pode clicar nelas depois para reescrever, mudar o estilo ou mover. Funciona também em páginas digitalizadas, onde o texto fica por cima da digitalização.",
      ],
      features: [
        { title: "Texto de verdade, não uma imagem", body: "As palavras adicionadas podem ser buscadas, copiadas e editadas depois." },
        { title: "O estilo que você escolher", body: "Escolha fonte, tamanho e cor, e mude quando quiser." },
        { title: "Qualquer caractere", body: "Símbolos de moeda, acentos e outras escritas são desenhados com uma fonte que os tem." },
      ],
      faq: [
        { q: "Posso mudar o texto depois de adicioná-lo?", a: "Sim. Clique nele para reescrever ou mudar o estilo, ou arraste-o para outro lugar." },
        { q: "Posso digitar em um documento digitalizado?", a: "Sim. O texto adicionado fica por cima da digitalização, como em qualquer outra página." },
        { q: "Meu PDF é enviado?", a: upload },
      ],
    },
    "annotate-pdf": {
      name: "Anotar PDF",
      action: "destacar e comentar um PDF",
      title: "Anotar PDF[[ grátis]] – Destaque, comente e desenhe | OnePDF",
      description:
        "Destaque, sublinhe e comente um PDF[[ grátis]]. Adicione notas, formas, setas, carimbos e desenhos que qualquer leitor de PDF mostra. Sem upload.",
      h1: "Destacar e comentar um PDF",
      lead: "Marque um PDF como faria no papel: destaques, notas, setas e carimbos, como anotações padrão que qualquer leitor mostra.",
      cta: "Escolher um PDF",
      steps: [
        { title: "Abra seu PDF", body: "Selecione-o ou solte-o aqui." },
        { title: "Faça suas marcações", body: "Arraste sobre as palavras para destacá-las, ou escolha uma nota, forma, seta ou caneta." },
        { title: "Salve", body: "Suas marcações são salvas como anotações padrão." },
      ],
      about: [
        "Destaques, sublinhados, tachados, notas, caixas de texto, formas, setas, traços à mão livre e carimbos como APROVADO, PAGO e RASCUNHO são salvos como anotações padrão de PDF. Aparecem no Adobe Reader, nos navegadores, no Pré-Visualização e em qualquer outro leitor de PDF, separados do conteúdo da página.",
        "A página Todos os comentários lista cada comentário e marcação do arquivo, então um documento revisado pode ser percorrido uma nota de cada vez.",
      ],
      features: [
        { title: "Marcações de texto", body: "Destaque, sublinhe, risque ou marque palavras com linha ondulada, em qualquer cor." },
        { title: "Notas e caixas de texto", body: "Fixe um comentário em um ponto, ou escreva em uma caixa na página." },
        { title: "Formas, setas e traços", body: "Caixas, círculos, linhas, setas, polígonos e desenho à mão livre." },
        { title: "Carimbos", body: "APROVADO, PAGO, RASCUNHO e outros, do tamanho da caixa que você desenhar." },
      ],
      faq: [
        { q: "Outras pessoas vão ver meus destaques e comentários?", a: "Sim. São anotações padrão de PDF, mostradas pelo Adobe Reader, navegadores, Pré-Visualização e qualquer outro leitor." },
        { q: "Posso ver todos os comentários em um só lugar?", a: "Sim. A página Todos os comentários lista cada comentário e marcação do arquivo." },
        { q: "Meu PDF é enviado?", a: upload },
      ],
    },
    "add-image-to-pdf": {
      name: "Adicionar imagem ao PDF",
      action: "adicionar uma imagem a um PDF",
      title: "Adicionar imagem ao PDF[[ grátis]] – Insira JPG ou PNG | OnePDF",
      description:
        "Insira uma imagem em um PDF[[ grátis]]: um logotipo, uma foto ou uma assinatura digitalizada, posicionada e dimensionada onde você desenhar. Sem upload.",
      h1: "Adicionar uma imagem a um PDF",
      lead: "Coloque um logotipo, uma foto ou uma assinatura digitalizada em qualquer página, no tamanho e no lugar que escolher.",
      cta: "Escolher um PDF",
      steps: [
        { title: "Abra seu PDF", body: "Selecione-o ou solte-o nesta página." },
        { title: "Posicione a imagem", body: "Escolha um JPG ou PNG no painel lateral e arraste uma caixa na página." },
        { title: "Salve", body: "A imagem é salva no PDF." },
      ],
      about: [
        "Coloque um logotipo em um papel timbrado, uma foto em um relatório ou uma assinatura digitalizada em um contrato. Escolha um JPG ou PNG, arraste uma caixa na página e a imagem se ajusta sem distorcer; um PNG transparente fica na página sem nenhum quadrado branco em volta.",
        "As imagens que você adiciona ainda podem ser movidas, redimensionadas e excluídas depois. Para a mesma imagem em todas as páginas, suave e na diagonal, use a Marca d’água.",
      ],
      features: [
        { title: "Mantém as proporções", body: "A imagem se ajusta à caixa que você desenha sem esticar." },
        { title: "PNGs transparentes", body: "Logotipos e assinaturas com fundo transparente ficam limpos na página." },
        { title: "Mova e redimensione depois", body: "As imagens que você adiciona podem ser movidas, redimensionadas e excluídas depois." },
      ],
      faq: [
        { q: "Quais formatos de imagem posso adicionar?", a: "JPG e PNG, incluindo PNGs com transparência." },
        { q: "Meu PDF é enviado?", a: upload },
      ],
    },
    "fill-pdf-form": {
      name: "Preencher formulário PDF",
      action: "preencher um formulário PDF",
      title: "Preencher formulário PDF online[[ grátis]] | OnePDF",
      description:
        "Preencha formulários PDF[[ grátis]]: digite nos campos de texto, marque caixas e escolha opções, depois salve ou incorpore o formulário. Nada é enviado.",
      h1: "Preencher um formulário PDF",
      lead: "Digite nos próprios campos de um formulário, marque as caixas e escolha as opções.",
      cta: "Escolher um formulário",
      steps: [
        { title: "Abra seu formulário", body: "Selecione o formulário PDF ou solte-o aqui." },
        { title: "Preencha os campos", body: "Cada campo aparece no painel lateral: digite, marque ou escolha." },
        { title: "Salve ou incorpore", body: "Salve o formulário preenchido, ou incorpore-o à página para enviar." },
      ],
      about: [
        "Muitos formulários PDF têm campos embutidos: caixas de texto, caixas de seleção, botões de opção e listas suspensas. O OnePDF lista cada campo no painel lateral, então um formulário longo pode ser preenchido de cima para baixo sem procurar a próxima caixa, e salva as respostas nos próprios campos do formulário.",
        "Quando terminar, incorpore o formulário para que as respostas façam parte da página e ninguém possa mudá-las. Um formulário que é só uma página impressa com linhas pode ser preenchido com Adicionar texto e assinado com Assinar PDF.",
      ],
      features: [
        { title: "Os campos do próprio formulário", body: "Campos de texto, caixas de seleção, botões de opção e listas suspensas são preenchidos como o formulário define." },
        { title: "Sem campos? Digite mesmo assim", body: "Para um formulário que é só uma página impressa, use Adicionar texto para escrever nas linhas." },
        { title: "Incorpore ao terminar", body: "Torne as respostas parte da página para que ninguém possa mudá-las." },
      ],
      faq: [
        { q: "E se meu formulário PDF não tiver campos preenchíveis?", a: "Use Adicionar texto para digitar em qualquer lugar da página, e Assinar para adicionar sua assinatura." },
        { q: "Posso assinar o formulário também?", a: "Sim. Desenhe sua assinatura, coloque uma imagem dela ou assine com um certificado na página Assinar." },
        { q: "Meu formulário é enviado?", a: upload },
      ],
    },
    "sign-pdf": {
      name: "Assinar PDF",
      action: "assinar um PDF",
      title: "Assinar PDF[[ grátis]] – Desenhe ou assine digitalmente | OnePDF",
      description:
        "Assine um PDF[[ grátis]]: desenhe sua assinatura, adicione uma imagem dela, ou assine e certifique com um certificado digital. Privado, sem upload.",
      h1: "Assinar um PDF",
      lead: "Desenhe sua assinatura na página, ou assine com um certificado para que qualquer pessoa confira que o documento não mudou desde então.",
      cta: "Escolher um PDF para assinar",
      steps: [
        { title: "Abra seu PDF", body: "Selecione o documento ou solte-o nesta página." },
        { title: "Assine", body: "Desenhe com a caneta, coloque uma imagem da sua assinatura ou escolha um certificado." },
        { title: "Salve", body: "Salve o PDF assinado no seu dispositivo." },
      ],
      about: [
        "Há duas formas de assinar um PDF. Uma assinatura desenhada é uma imagem da sua letra na página: desenhe-a ou coloque uma imagem dela. Uma assinatura digital é criptográfica: registra quem assinou, com um certificado, e os leitores de PDF podem conferir que nada mudou desde então.",
        "Use um certificado emitido para você, ou crie um autoassinado na página Assinar. Seu certificado e a senha dele são usados no seu dispositivo e nunca são enviados, com login ou sem.",
      ],
      features: [
        { title: "Desenhe", body: "Assine com o mouse, o trackpad ou o dedo, em qualquer cor." },
        { title: "Assinaturas digitais", body: "Assine ou certifique com seu próprio certificado .p12 ou .pfx, ou crie um novo aqui." },
        { title: "Confira assinaturas", body: "Veja se as assinaturas que um documento já tem estão intactas, e quem assinou." },
      ],
      faq: [
        { q: "Qual é a diferença entre desenhar e uma assinatura digital?", a: "Uma assinatura desenhada é uma imagem da sua letra na página. Uma assinatura digital é criptográfica: os leitores de PDF podem conferir quem assinou e se algo mudou depois." },
        { q: "Preciso de um certificado para assinar?", a: "Só para uma assinatura digital. Você pode usar um emitido para você, ou criar um autoassinado na página Assinar. Desenhar uma assinatura não precisa de nada." },
        { q: "Meu PDF ou certificado é enviado?", a: `${upload} Seu certificado e a senha dele nunca são enviados, com login ou sem.` },
      ],
    },
    "redact-pdf": {
      name: "Tarjar PDF",
      action: "tarjar um PDF",
      title: "Tarjar PDF[[ grátis]] – Remova texto de vez | OnePDF",
      description:
        "Tarje um PDF[[ grátis]]: cubra texto e imagens e remova de vez o que está embaixo, para que não possa ser copiado nem buscado. Sem upload.",
      h1: "Tarjar um PDF",
      lead: "Cubra nomes, números e imagens.",
      cta: "Escolher um PDF",
      steps: [
        { title: "Abra seu PDF", body: "Selecione-o ou solte-o nesta página." },
        { title: "Marque o que remover", body: "Arraste caixas sobre o texto e as imagens que quer tarjar." },
        { title: "Aplique e salve", body: "Aplicar remove o conteúdo e reescreve o arquivo para que não sobre nenhuma cópia." },
      ],
      about: [
        "Uma caixa preta desenhada sobre um texto o esconde na tela, mas as palavras costumam continuar no arquivo, onde qualquer pessoa pode selecioná-las, copiá-las ou buscá-las. Tarjar de verdade as remove. O OnePDF apaga da página o texto e as imagens sob cada caixa e depois reconstrói o arquivo para que nenhuma versão anterior os guarde.",
        "Cada área marcada aparece em uma lista antes de aplicar, então você pode revisar e tirar qualquer uma. A tarja é feita no seu dispositivo; para a máxima privacidade, tarje sem login, assim o original sem tarja nunca é salvo em uma conta.",
      ],
      features: [
        { title: "Removido de verdade", body: "As palavras sob uma tarja são apagadas da página, então não podem ser selecionadas, copiadas nem buscadas." },
        { title: "Nenhuma cópia escondida", body: "O arquivo é reescrito depois da tarja, então o texto original não fica em uma versão anterior." },
        { title: "Revise antes de aplicar", body: "Cada área marcada aparece em uma lista; tire qualquer uma antes de aplicar." },
      ],
      faq: [
        { q: "O texto tarjado some mesmo?", a: "Sim. O texto e as imagens sob cada caixa são apagados da página, e o arquivo é reconstruído para que nenhuma versão anterior os guarde." },
        { q: "Posso desfazer uma tarja?", a: "Antes de aplicar, sim: as marcações podem ser tiradas da lista. Depois de aplicar e salvar, o conteúdo some de vez." },
        { q: "Meu PDF é enviado?", a: `${upload} Isso importa ainda mais em um documento que você vai tarjar: com login, o arquivo é salvo na sua conta ao ser aberto, sem tarja, e substituído pelo arquivo tarjado quando você salva. Para manter o original fora da sua conta, tarje sem login ou escolha “Manter só neste dispositivo” para ele.` },
      ],
    },
    "watermark-pdf": {
      name: "Marca d’água no PDF",
      action: "adicionar marca d’água a um PDF",
      title: "Marca d’água no PDF[[ grátis]] – Texto ou logotipo | OnePDF",
      description:
        "Coloque marca d’água em um PDF[[ grátis]]: CONFIDENCIAL, RASCUNHO ou seu logotipo em todas as páginas, no ângulo e na opacidade que escolher. Sem upload.",
      h1: "Adicionar marca d’água a um PDF",
      lead: "Carimbe texto ou um logotipo nas páginas: suave, na diagonal, em todas as páginas ou nas que escolher.",
      cta: "Escolher um PDF",
      steps: [
        { title: "Abra seu PDF", body: "Selecione-o ou solte-o aqui." },
        { title: "Configure a marca d’água", body: "Digite o texto ou escolha uma imagem, e ajuste tamanho, cor, ângulo e opacidade." },
        { title: "Aplique e salve", body: "A marca d’água é adicionada às páginas; salve para mantê-la." },
      ],
      about: [
        "Marque um documento como CONFIDENCIAL ou RASCUNHO, ou coloque seu logotipo em todas as páginas. Digite o texto ou escolha um PNG ou JPG, e ajuste tamanho, cor, ângulo e opacidade: na diagonal e suave, ou reta e forte.",
        "Aplique em todas as páginas ou em um intervalo. Uma marca d’água adicionada com o OnePDF pode ser removida de novo com o OnePDF, antes ou depois de salvar.",
      ],
      features: [
        { title: "Texto ou imagem", body: "Palavras como CONFIDENCIAL ou RASCUNHO, ou seu logotipo em PNG ou JPG." },
        { title: "O ângulo e a opacidade que quiser", body: "Na diagonal, reta ou qualquer meio-termo, tão suave ou forte quanto quiser." },
        { title: "Todas as páginas ou algumas", body: "Coloque a marca d’água no documento inteiro ou em um intervalo de páginas." },
      ],
      faq: [
        { q: "Posso usar meu logotipo como marca d’água?", a: "Sim. Escolha um PNG ou JPG; PNGs transparentes funcionam melhor." },
        { q: "Posso remover uma marca d’água depois?", a: "Uma marca d’água adicionada aqui pode ser removida de novo com o OnePDF antes ou depois de salvar." },
        { q: "Meu PDF é enviado?", a: upload },
      ],
    },
    "add-page-numbers-to-pdf": {
      name: "Numerar páginas",
      action: "numerar as páginas de um PDF",
      title: "Numerar páginas de PDF[[ grátis]] | OnePDF",
      description:
        "Numere as páginas de um PDF[[ grátis]]: escolha onde, o número inicial e um prefixo como “Página”. Cabeçalhos e rodapés também. Sem upload.",
      h1: "Adicionar números de página a um PDF",
      lead: "Numere todas as páginas: embaixo no centro, em cima à direita ou onde quiser, começando por qualquer número.",
      cta: "Escolher um PDF",
      steps: [
        { title: "Abra seu PDF", body: "Selecione-o ou solte-o nesta página." },
        { title: "Escolha o estilo", body: "Posição, primeiro número, prefixo e tamanho, ou uma linha de cabeçalho e rodapé." },
        { title: "Aplique e salve", body: "Os números são adicionados; salve para mantê-los." },
      ],
      about: [
        "Numere as páginas em cima ou embaixo, à esquerda, no centro ou à direita, começando por qualquer número, com zeros à esquerda como 001 se quiser, e com uma palavra como “Página” antes do número.",
        "Escolha quais páginas numerar, para que uma capa fique sem número, e adicione ao mesmo tempo uma linha de cabeçalho ou rodapé em todas as páginas. Numerar depois de juntar dá uma só sequência ao que eram arquivos separados.",
      ],
      features: [
        { title: "Seis posições", body: "Em cima ou embaixo; à esquerda, no centro ou à direita." },
        { title: "Seu próprio formato", body: "Comece por qualquer número, complete com zeros como 001 e adicione palavras como “Página” antes." },
        { title: "Cabeçalhos e rodapés", body: "Adicione também uma linha de texto no topo ou no pé de cada página." },
      ],
      faq: [
        { q: "Posso começar a numeração por um número diferente de 1?", a: "Sim. Defina o primeiro número e escolha quais páginas numerar." },
        { q: "Meu PDF é enviado?", a: upload },
      ],
    },
    "merge-pdf": {
      name: "Juntar PDF",
      action: "juntar arquivos PDF",
      title: "Juntar PDF[[ grátis]] – Combine PDFs em segundos | OnePDF",
      description:
        "Junte arquivos PDF em um só[[ grátis]]. Coloque-os na ordem que quiser e combine em segundos, no navegador, então seus arquivos nunca são enviados.",
      h1: "Juntar arquivos PDF",
      lead: "Combine vários PDFs em um só documento, na ordem que você escolher.",
      cta: "Escolher arquivos PDF",
      steps: [
        { title: "Escolha seus PDFs", body: "Selecione dois ou mais arquivos de uma vez, ou solte-os nesta página." },
        { title: "Coloque em ordem", body: "O primeiro abre; os outros esperam na lista Juntar, onde você pode reordená-los." },
        { title: "Junte e salve", body: "Clique em Juntar e depois salve o PDF combinado." },
      ],
      about: [
        "A junção acontece no seu computador, então não há upload para esperar nem limite de arquivos além da memória do seu dispositivo. Escolha os PDFs juntos: o primeiro abre, e os outros esperam na lista Juntar, onde você pode colocá-los em ordem antes de clicar em Juntar.",
        "O primeiro arquivo é mantido exatamente como era e as páginas dos outros são adicionadas depois dele, qualquer que seja o tamanho de página. Antes de salvar, você ainda pode reordenar, girar ou excluir páginas do documento juntado, numerar as páginas ou comprimi-lo.",
      ],
      features: [
        { title: "Quantos arquivos quiser", body: "Junte quantos PDFs quiser, com qualquer tamanho de página." },
        { title: "O primeiro arquivo intacto", body: "O primeiro PDF é mantido exatamente como era, e as páginas dos outros arquivos são adicionadas depois dele." },
        { title: "Edite o resultado", body: "Reordene, exclua ou gire páginas do PDF juntado antes de salvar." },
      ],
      faq: [
        { q: "Há limite de quantos PDFs posso juntar?", a: "Não há limite fixo, só a memória do seu dispositivo. A junção acontece no seu computador, não em um servidor." },
        { q: "Posso mudar a ordem?", a: "Sim. Mova os arquivos para cima e para baixo na lista Juntar antes de juntar, e as páginas no painel Páginas depois." },
        { q: "Meus arquivos são enviados?", a: upload },
      ],
    },
    "split-pdf": {
      name: "Dividir PDF",
      action: "dividir um PDF",
      title: "Dividir PDF[[ grátis]] – Separe páginas em novos arquivos | OnePDF",
      description:
        "Divida um PDF em arquivos separados[[ grátis]]: cada página sozinha, ou intervalos como 1-3, 4-9. Funciona no navegador, sem upload.",
      h1: "Dividir um PDF",
      lead: "Divida um PDF em arquivos menores: um por página, ou os intervalos de páginas que você digitar.",
      cta: "Escolher um PDF",
      steps: [
        { title: "Abra seu PDF", body: "Selecione-o ou solte-o nesta página." },
        { title: "Escolha como dividir", body: "Cada página como um arquivo, ou intervalos como 1-3, 5, 8-10." },
        { title: "Salve os arquivos", body: "Escolha uma pasta e cada parte é salva como um PDF próprio." },
      ],
      about: [
        "Divida um PDF longo em um arquivo por página, ou nos intervalos que você digitar, como 1-3, 5, 8-10. Cada parte é salva como um PDF próprio na pasta que você escolher, numerada em ordem, e o original não muda.",
        "É o jeito mais rápido de enviar um só capítulo, separar documentos digitalizados que passaram juntos ou tirar as páginas que alguém precisa assinar.",
      ],
      features: [
        { title: "Por página ou por intervalo", body: "Um arquivo por página, ou exatamente os intervalos que você digitar." },
        { title: "Direto para uma pasta", body: "Todas as partes vão para a pasta que você escolher, numeradas em ordem." },
        { title: "Original intacto", body: "Dividir grava arquivos novos; seu PDF não muda." },
      ],
      faq: [
        { q: "Como extraio só algumas páginas?", a: "Digite um intervalo como 2-4 e salve, ou use Extrair páginas." },
        { q: "Meu PDF é enviado?", a: upload },
      ],
    },
    "compress-pdf": {
      name: "Comprimir PDF",
      action: "comprimir um PDF",
      title: "Comprimir PDF[[ grátis]] – Reduza o tamanho do PDF | OnePDF",
      description:
        "Comprima um PDF[[ grátis]] e deixe-o pequeno o bastante para enviar por e-mail. Três níveis, texto nítido. Nada é enviado: roda no seu dispositivo.",
      h1: "Comprimir um PDF",
      lead: "Deixe um PDF menor para e-mail e web, escolhendo quanto as imagens são comprimidas enquanto o texto continua nítido.",
      cta: "Escolher um PDF",
      steps: [
        { title: "Abra seu PDF", body: "Selecione-o ou solte-o nesta página. O tamanho atual aparece." },
        { title: "Escolha um nível", body: "Leve mantém as imagens em tamanho total; Equilibrado as reduz; Mínimo é para e-mail." },
        { title: "Comprima e salve", body: "Veja quanto diminuiu e depois baixe ou salve." },
      ],
      about: [
        "A maior parte do tamanho de um PDF grande costuma ser imagens: digitalizações, fotos e imagens coladas na resolução máxima da câmera. O OnePDF as reduz e recomprime, corta as fontes incorporadas para as letras que o documento usa e remove imagens repetidas e objetos sem uso. Texto e desenhos vetoriais nunca são tocados, então continuam nítidos em todos os níveis.",
        "Leve mantém as imagens em tamanho total, Equilibrado as reduz e Mínimo gera um arquivo para e-mail e web. Você vê quanto diminuiu antes de salvar, e se um nível não deixar o arquivo menor, ele fica exatamente como estava.",
      ],
      features: [
        { title: "Texto continua nítido", body: "Só as imagens são reduzidas e recomprimidas; texto e desenhos não são tocados." },
        { title: "Fontes enxutas", body: "As fontes incorporadas são cortadas para as letras que o documento usa." },
        { title: "Sem duplicatas", body: "Imagens repetidas e objetos sem uso são removidos do arquivo." },
      ],
      faq: [
        { q: "Comprimir reduz a qualidade?", a: "Texto e desenhos vetoriais mantêm a qualidade total em todos os níveis. As imagens são reduzidas e recomprimidas mais em Equilibrado e Mínimo." },
        { q: "E se o arquivo não diminuir?", a: "Se um nível não deixar o arquivo menor, ele fica exatamente como estava, e você pode tentar um nível mais forte." },
        { q: "Meu PDF é enviado?", a: upload },
      ],
    },
    "rotate-pdf": {
      name: "Girar PDF",
      action: "girar as páginas de um PDF",
      title: "Girar PDF[[ grátis]] – Gire páginas e salve | OnePDF",
      description:
        "Gire páginas de PDF[[ grátis]]: gire uma página ou o documento inteiro em 90° e salve assim. Funciona no navegador, sem upload.",
      h1: "Girar páginas de PDF",
      lead: "Acerte páginas de lado ou de cabeça para baixo: uma de cada vez ou todas de uma vez, e salve assim.",
      cta: "Escolher um PDF",
      steps: [
        { title: "Abra seu PDF", body: "Selecione-o ou solte-o nesta página." },
        { title: "Gire as páginas", body: "No painel Páginas, gire para a esquerda ou para a direita a página que está na tela." },
        { title: "Salve", body: "As páginas continuam giradas onde quer que o PDF seja aberto." },
      ],
      about: [
        "Páginas digitalizadas muitas vezes saem de lado ou de cabeça para baixo. Gire-as no painel Páginas, uma de cada vez, e o giro é gravado no arquivo, então cada página fica certa em qualquer leitor, não só na sua tela.",
        "Desfazer também funciona com giros. O mesmo painel reordena, copia e exclui páginas, então uma digitalização pode ser acertada de uma vez.",
      ],
      features: [
        { title: "Salvo no arquivo", body: "O giro é gravado no PDF, não só na sua visualização." },
        { title: "Página por página", body: "Gire só as páginas que precisam." },
        { title: "Desfazer", body: "Mudou de ideia? Desfazer funciona com giros também." },
      ],
      faq: [
        { q: "O giro continua quando eu enviar o PDF?", a: "Sim. Ele é salvo no arquivo, então qualquer leitor mostra a página girada." },
        { q: "Meu PDF é enviado?", a: upload },
      ],
    },
    "delete-pdf-pages": {
      name: "Excluir páginas do PDF",
      action: "excluir páginas de um PDF",
      title: "Excluir páginas do PDF[[ grátis]] – Remova páginas | OnePDF",
      description:
        "Exclua páginas de um PDF[[ grátis]]: remova páginas em branco, extras ou privadas e salve o resto. Funciona no navegador; nada é enviado.",
      h1: "Excluir páginas de um PDF",
      lead: "Remova as páginas de que você não precisa e fique com o resto.",
      cta: "Escolher um PDF",
      steps: [
        { title: "Abra seu PDF", body: "Selecione-o ou solte-o nesta página." },
        { title: "Exclua páginas", body: "Vá até uma página e exclua-a no painel Páginas." },
        { title: "Salve", body: "Salve o PDF sem essas páginas." },
      ],
      about: [
        "Remova páginas em branco de uma digitalização, a capa que alguém adicionou ou páginas com dados que você não quer enviar. Percorra o documento e exclua páginas no painel Páginas; Desfazer traz de volta a errada até você salvar.",
        "Para ficar só com algumas páginas de um documento longo, Extrair páginas é mais rápido: digite os intervalos que quer e salve-os como um arquivo novo.",
      ],
      features: [
        { title: "Página por página", body: "Percorra o documento e exclua exatamente as páginas que escolher." },
        { title: "Desfazer", body: "Excluiu a página errada? Desfazer traz de volta." },
        { title: "Ou fique só com algumas", body: "Para manter só algumas páginas, use Extrair páginas." },
      ],
      faq: [
        { q: "Posso recuperar uma página excluída?", a: "Sim, com Desfazer, até salvar. Depois de salvar, abra o arquivo original de novo." },
        { q: "Meu PDF é enviado?", a: upload },
      ],
    },
    "organize-pdf": {
      name: "Organizar PDF",
      action: "organizar as páginas de um PDF",
      title: "Organizar PDF[[ grátis]] – Reordene, adicione e copie páginas | OnePDF",
      description:
        "Organize um PDF[[ grátis]]: reordene páginas, adicione páginas em branco, duplique, gire e exclua, e salve. No navegador, sem upload.",
      h1: "Organizar as páginas de um PDF",
      lead: "Coloque as páginas na ordem certa, adicione páginas em branco, copie, gire e exclua: tudo em um só lugar.",
      cta: "Escolher um PDF",
      steps: [
        { title: "Abra seu PDF", body: "Selecione-o ou solte-o nesta página." },
        { title: "Reorganize", body: "Mova a página da tela para antes ou depois, copie, adicione uma página em branco, gire ou exclua." },
        { title: "Salve", body: "Salve o PDF reorganizado." },
      ],
      about: [
        "O painel Páginas é onde um PDF é colocado em ordem: mova uma página para antes ou depois, insira páginas em branco, duplique uma página, gire ou exclua, com desfazer em cada passo.",
        "Para trazer páginas de outros PDFs, junte-os primeiro e depois organize todas as páginas aqui. O resultado é salvo como um só PDF no seu dispositivo.",
      ],
      features: [
        { title: "Reordenar", body: "Mova qualquer página para antes ou depois no documento." },
        { title: "Adicionar e duplicar", body: "Insira páginas em branco e copie as que já existem." },
        { title: "Todas as ferramentas de página juntas", body: "Gire e exclua no mesmo painel, com desfazer em cada passo." },
      ],
      faq: [
        { q: "Posso combinar páginas de outros PDFs?", a: "Sim. Use Juntar PDF para adicionar outros arquivos e depois reordene as páginas aqui." },
        { q: "Meu PDF é enviado?", a: upload },
      ],
    },
    "extract-pdf-pages": {
      name: "Extrair páginas do PDF",
      action: "extrair páginas de um PDF",
      title: "Extrair páginas do PDF[[ grátis]] – Fique com as que precisa | OnePDF",
      description:
        "Extraia páginas de um PDF para um arquivo novo[[ grátis]]: digite intervalos como 2-5, 9 e salve só essas. Privado: nada é enviado.",
      h1: "Extrair páginas de um PDF",
      lead: "Salve só as páginas de que precisa como um PDF novo, deixando o original como está.",
      cta: "Escolher um PDF",
      steps: [
        { title: "Abra seu PDF", body: "Selecione-o ou solte-o nesta página." },
        { title: "Digite as páginas", body: "Informe intervalos como 2-5, 9 no painel Dividir." },
        { title: "Salve o PDF novo", body: "As páginas escolhidas são salvas como um arquivo próprio." },
      ],
      about: [
        "Digite as páginas de que precisa, como páginas avulsas e intervalos do tipo 2-5, 9, e elas são salvas como um PDF novo. Vários intervalos viram vários arquivos de uma vez, e o original mantém todas as páginas.",
        "Extrair e Dividir são a mesma ferramenta: Dividir também pode salvar cada página como um arquivo próprio.",
      ],
      features: [
        { title: "Intervalos exatos", body: "Páginas avulsas e intervalos, em qualquer combinação." },
        { title: "Original sem mudanças", body: "Um arquivo novo é gravado; seu PDF mantém todas as páginas." },
        { title: "Vários de uma vez", body: "Vários intervalos viram vários arquivos de uma só vez." },
      ],
      faq: [
        { q: "Qual é a diferença entre Extrair e Dividir?", a: "São a mesma ferramenta: Extrair salva os intervalos que você digita, e Dividir também pode salvar cada página como um arquivo próprio." },
        { q: "Meu PDF é enviado?", a: upload },
      ],
    },
    "protect-pdf": {
      name: "Proteger PDF",
      action: "proteger um PDF com senha",
      title: "Proteger PDF com senha[[ grátis]] – Criptografe um PDF | OnePDF",
      description:
        "Proteja um PDF com senha[[ grátis]]: criptografe-o para que só abra com a sua senha. Feito no seu dispositivo, então o arquivo nunca sai dele.",
      h1: "Proteger um PDF com senha",
      lead: "Tranque um PDF com uma senha, para que só as pessoas a quem você a der possam abri-lo.",
      cta: "Escolher um PDF",
      steps: [
        { title: "Abra seu PDF", body: "Selecione-o ou solte-o nesta página." },
        { title: "Defina uma senha", body: "Digite-a duas vezes no painel Senha." },
        { title: "Salve", body: "O PDF salvo pede a senha antes de abrir." },
      ],
      about: [
        "Uma senha definida aqui criptografa o conteúdo do arquivo, então o PDF não abre em nenhum leitor sem ela. Não é só uma marcação que um leitor pode ignorar.",
        "A senha e o arquivo ficam no seu dispositivo. Guarde bem a senha: ela não pode ser recuperada, e é isso que a torna segura. Para mudar ou remover depois, abra o PDF com a senha e use o painel Senha.",
      ],
      features: [
        { title: "Criptografado, não só marcado", body: "O conteúdo do arquivo é criptografado com a sua senha." },
        { title: "Mude ou remova depois", body: "Abra com a senha para definir uma nova ou removê-la." },
        { title: "Privado por natureza", body: "A senha e o arquivo nunca saem do seu dispositivo." },
      ],
      faq: [
        { q: "E se eu esquecer a senha?", a: "Ela não pode ser recuperada; é isso que a torna segura. Guarde-a em um lugar seguro." },
        { q: "Posso remover a senha depois?", a: "Sim. Abra o PDF com a senha e remova-a no painel Senha; veja Desbloquear PDF." },
        { q: "Meu PDF ou minha senha são enviados?", a: upload },
      ],
    },
    "unlock-pdf": {
      name: "Desbloquear PDF",
      action: "remover a senha de um PDF",
      title: "Desbloquear PDF[[ grátis]] – Remova a senha de um PDF | OnePDF",
      description:
        "Remova a senha de um PDF que você consegue abrir[[, grátis]]: digite-a uma vez e salve uma cópia que abre sem ela. No navegador, sem upload.",
      h1: "Remover a senha de um PDF",
      lead: "Abra o PDF com a senha uma vez e salve uma cópia sem ela.",
      cta: "Escolher um PDF bloqueado",
      steps: [
        { title: "Abra seu PDF", body: "Selecione-o e digite a senha quando pedir." },
        { title: "Remova a senha", body: "No painel Senha, remova-a." },
        { title: "Salve", body: "A cópia salva abre sem senha." },
      ],
      about: [
        "Digitar uma senha toda vez que abre seu próprio extrato ou holerite cansa. Abra o PDF com a senha uma vez, remova-a no painel Senha e salve uma cópia que abre sem ela. Páginas, texto, formulários e marcadores continuam como estavam.",
        "O OnePDF não quebra senhas: você precisa saber a senha. Ela é usada no seu dispositivo e nunca é enviada a lugar nenhum.",
      ],
      features: [
        { title: "Para arquivos que você consegue abrir", body: "Você precisa da senha uma vez; o OnePDF não quebra senhas." },
        { title: "Nada mais muda", body: "Páginas, texto, formulários e marcadores continuam como estavam." },
        { title: "No seu dispositivo", body: "A senha nunca é enviada a lugar nenhum." },
      ],
      faq: [
        { q: "O OnePDF desbloqueia um PDF sem a senha?", a: "Não. Você precisa saber a senha para abrir o arquivo; depois o OnePDF salva uma cópia sem ela." },
        { q: "Meu PDF ou minha senha são enviados?", a: upload },
      ],
    },
    "ocr-pdf": {
      name: "OCR em PDF",
      action: "fazer OCR em um PDF digitalizado",
      title: "OCR em PDF[[ grátis]] – Torne PDFs digitalizados editáveis | OnePDF",
      description:
        "Faça OCR em um PDF digitalizado[[ grátis]]: reconheça as palavras para buscar, copiar e editar. Cerca de 50 idiomas, no seu próprio dispositivo.",
      h1: "Fazer OCR em um PDF digitalizado",
      lead: "Reconheça as palavras de páginas digitalizadas e fotos de documentos.",
      cta: "Escolher um PDF digitalizado",
      steps: [
        { title: "Abra sua digitalização", body: "Escolha o PDF, ou uma foto, que vira PDF." },
        { title: "Reconheça", body: "Clique em Reconhecer; as palavras são lidas no seu dispositivo, usando o chip gráfico quando possível." },
        { title: "Edite ou converta", body: "Clique em qualquer palavra para editá-la, ou converta o documento para Word, Excel ou texto." },
      ],
      about: [
        "Uma página digitalizada é uma imagem de texto: não dá para buscar, copiar nem editar. O OCR, reconhecimento óptico de caracteres, encontra as palavras na imagem e as adiciona à página como texto. O OnePDF roda os modelos de reconhecimento do PaddleOCR no seu navegador, no seu próprio dispositivo, em cerca de 50 idiomas, entre eles inglês, chinês, japonês, francês, espanhol, alemão e português.",
        "Depois de reconhecidas, as palavras podem ser buscadas e copiadas, editadas como qualquer outro texto e convertidas com PDF para Word, Excel ou texto. Fotos de documentos também funcionam: uma imagem abre primeiro como PDF.",
      ],
      features: [
        { title: "Reconhecimento moderno", body: "Os modelos PP-OCRv6 do PaddleOCR, que leem inglês, a maioria dos idiomas europeus, chinês e japonês." },
        { title: "Edite a própria digitalização", body: "As palavras reconhecidas podem ser reescritas sobre a página digitalizada, mantendo o papel por trás." },
        { title: "Privado", body: "O reconhecimento roda no seu navegador; a digitalização nunca é enviada a um serviço de OCR." },
      ],
      faq: [
        { q: "Quais idiomas o OCR reconhece?", a: "Cerca de 50: inglês, chinês, japonês e dezenas de idiomas de escrita latina, como francês, espanhol, alemão e português. Os modelos adequados aos idiomas do seu navegador são escolhidos para você. Letras com ponto embaixo, como no iorubá, ainda não são reconhecidas." },
        { q: "O OCR roda em um servidor?", a: "Não. Os modelos de reconhecimento rodam no seu navegador, no seu próprio dispositivo: o reconhecimento de texto nunca usa um servidor, com login ou sem." },
        { q: "Posso converter uma digitalização para Word depois do OCR?", a: "Sim. Depois que as palavras são reconhecidas, PDF para Word, Excel e texto as usam." },
      ],
    },
  },
};
