#!/usr/bin/env bash
# OnePDF, 2026-10-07: the owner's list of that day, built and tested, swapped
# in the way README.md "Hosting" does it, keeping the live copy as onepdf.old.
#
#   sudo bash /var/one_pdf/OnePDFWeb/deploy-20261007.sh
#
# What goes out (remaining.md has the whole list), on top of the 2026-10-03
# round that was staged and never deployed (deploy-20261003.sh), which this
# build includes:
#   - text recognition no longer hangs on devices with four or more cores:
#     ONNX Runtime's threads started OnePDF's own worker, which never answered
#     them (src/ocr/pipeline.ts); "Loading OCR x%", then each step; Cancel;
#     closing the file or opening another stops it; a stalled download gives
#     up; phones use less memory;
#   - a scan's tools wait for Recognise text;
#   - the home page's tagline, "Saved to your account" and the Create a PDF
#     button gone; the account and dark mode at the top right; the footer's
#     year this year; nothing of another colour under the footer on a phone;
#   - /onepdf/privacy is OnePDF's own page (the app's policy, word for word),
#     the web's policy /onepdf/privacy-policy;
#   - a card whose picture will not load uses the account's, or draws one.
#
# Rollback:
#   cd /var/www/onepdf-web && mv onepdf onepdf.bad && mv onepdf.old onepdf
#   cp /etc/nginx/backup-20261007/tensoractivity.com.<stamp> /etc/nginx/sites-available/tensoractivity.com && nginx -t && systemctl reload nginx

set -euo pipefail

WEB=/var/one_pdf/OnePDFWeb/web
LIVE=/var/www/onepdf-web
NGINX_LIVE=/etc/nginx/sites-available/tensoractivity.com
NGINX_NEW=/var/TensorActivity/deploy/nginx/tensoractivity.com.conf
BACKUP=/etc/nginx/backup-20261007
NODE=/var/one_pdf/OnePDFWeb/.tools/node-v22.23.3-linux-x64/bin
export PATH="${NODE}:${PATH}"
STAMP=$(date +%Y%m%d-%H%M%S)

df -h / | tail -1
for page in index.html privacy.html privacy-policy.html sitemap.xml sw.js; do
  test -f "${WEB}/dist-staged/${page}" || { echo "dist-staged has no ${page}: build it first (README, Hosting)" >&2; exit 1; }
done

echo "== stage beside the live copy"
rm -rf "${LIVE}/onepdf.new"
rsync -a --delete "${WEB}/dist-staged/" "${LIVE}/onepdf.new/"
node "${WEB}/scripts/compress.mjs" "${LIVE}/onepdf.new"
# The last build's assets too: a page open from before still loads its own.
cp --update=none "${LIVE}/onepdf/assets/"* "${LIVE}/onepdf.new/assets/"

echo "== swap"
rm -rf "${LIVE}/onepdf.old"
mv "${LIVE}/onepdf" "${LIVE}/onepdf.old"
mv "${LIVE}/onepdf.new" "${LIVE}/onepdf"

echo "== nginx: /onepdf/privacy from OnePDF's build"
mkdir -p "${BACKUP}"
cp -p "${NGINX_LIVE}" "${BACKUP}/tensoractivity.com.${STAMP}"
cp "${NGINX_NEW}" "${NGINX_LIVE}"
if ! nginx -t; then
  echo "nginx -t failed: putting the previous file back" >&2
  cp -p "${BACKUP}/tensoractivity.com.${STAMP}" "${NGINX_LIVE}"
  exit 1
fi
systemctl reload nginx

echo "== check"
for path in /onepdf/ /onepdf/privacy /onepdf/privacy-policy /onepdf/merge-pdf /onepdf/edit-pdf /onepdf/sitemap.xml /onepdf/sw.js; do
  printf '%s %s\n' "$(curl -s -o /dev/null -w '%{http_code}' "https://tensoractivity.com${path}")" "${path}"
done
curl -s https://tensoractivity.com/onepdf/privacy | grep -q 'class="article-legal"' && echo "the app's policy is OnePDF's own page"
curl -s https://tensoractivity.com/onepdf/ | grep -q 'Free PDF editor' && echo "WARNING: the old home page is still served" || echo "the new home page is served"
echo "rollback: cd ${LIVE} && mv onepdf onepdf.bad && mv onepdf.old onepdf; nginx file: ${BACKUP}/tensoractivity.com.${STAMP}"
