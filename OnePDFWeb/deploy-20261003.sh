#!/usr/bin/env bash
# OnePDF, 2026-10-03: the site rebuilt with this round's work, swapped in the
# way README.md "Hosting" does it, keeping the live copy as onepdf.old.
#
#   sudo bash /var/one_pdf/OnePDFWeb/deploy-20261003.sh [--with-tool-page-extras]
#
# What goes out (remaining.md has the whole list):
#   - the engine: older PDFs editable again, page labels kept on page edits,
#     Word lists and links set right, Word files .NET writes recognised;
#   - Save no longer loses a paragraph edit made just before it;
#   - a file saved to an account over a slow line keeps the picture, name
#     and star it was given while uploading (the owner's iPhone, 3 October);
#   - Fill form shows each field as what it is;
#   - the writer: /create-pdf, Create a PDF, Blank pages;
#   - one sign-out: an open tab follows a sign-out on the account page;
#   - SEO: sitemap.xml, structured data naming OnePDF's own home;
#   - with --with-tool-page-extras, each tool's features, questions and
#     related tools on its page (the SEO choice in the proposal: off unless asked).
#
# Rollback: mv onepdf onepdf.bad && mv onepdf.old onepdf (in /var/www/onepdf-web).

set -euo pipefail

WEB=/var/one_pdf/OnePDFWeb/web
LIVE=/var/www/onepdf-web
NODE=/var/one_pdf/OnePDFWeb/.tools/node-v22.23.3-linux-x64/bin
export PATH="${NODE}:${PATH}"

EXTRAS=""
[ "${1:-}" = "--with-tool-page-extras" ] && EXTRAS=1

df -h / | tail -1
cd "${WEB}"

echo "== build (into dist-staged/, leaving dist/ as it was)"
ONEPDF_BASE=/onepdf/ ONEPDF_ORIGIN=https://tensoractivity.com ONEPDF_OUT_DIR="${WEB}/dist-staged" \
  ONEPDF_SEO_TOOL_EXTRAS="${EXTRAS}" node scripts/build-site.mjs
test -f dist-staged/index.html && test -f dist-staged/sitemap.xml && test -f dist-staged/create-pdf.html

echo "== stage beside the live copy"
rm -rf "${LIVE}/onepdf.new"
rsync -a --delete dist-staged/ "${LIVE}/onepdf.new/"
node scripts/compress.mjs "${LIVE}/onepdf.new"
# The last build's assets too: a page open from before still loads its own.
cp --update=none "${LIVE}/onepdf/assets/"* "${LIVE}/onepdf.new/assets/"

echo "== swap"
rm -rf "${LIVE}/onepdf.old"
mv "${LIVE}/onepdf" "${LIVE}/onepdf.old"
mv "${LIVE}/onepdf.new" "${LIVE}/onepdf"

echo "== check"
for path in /onepdf/ /onepdf/create-pdf /onepdf/sitemap.xml /onepdf/pdf-to-word; do
  printf '%s %s\n' "$(curl -s -o /dev/null -w '%{http_code}' "https://tensoractivity.com${path}")" "${path}"
done
curl -s https://tensoractivity.com/onepdf/ | grep -q '"url":"https://tensoractivity.com/onepdf/"' && echo "structured data names OnePDF's home"
echo "rollback: cd ${LIVE} && mv onepdf onepdf.bad && mv onepdf.old onepdf"
