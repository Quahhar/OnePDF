#!/usr/bin/env bash
# OnePDF, 2026-10-08: what search engines see. Swapped in the way README.md
# "Hosting" does it, keeping the live copy as onepdf.old.
#
#   bash /var/one_pdf/OnePDFWeb/deploy-20261008-seo.sh
#
# What goes out:
#   - the home page says what OnePDF is below the files, with every tool and
#     why to use it; tool pages show how each tool works, its features, its
#     questions, its guides and the tools to try next;
#   - seven guides at /onepdf/guides; About, Contact and Pricing written;
#   - a picture for every page's shared link (og/);
#   - the sitemap dates each page by when it last changed;
#   - nginx: each page's other addresses and .html addresses redirect (301)
#     to the page's own, from dist-staged-nginx/redirects.conf;
#   - the IndexNow key, beside the pages.
#
# Rollback:
#   cd /var/www/onepdf-web && mv onepdf onepdf.bad && mv onepdf.old onepdf
#   cp /etc/nginx/backup-20261008/tensoractivity.com.<stamp> /etc/nginx/sites-available/tensoractivity.com
#   (the snippets are only read where that file includes them) && nginx -t && systemctl reload nginx

set -euo pipefail

WEB=/var/one_pdf/OnePDFWeb/web
LIVE=/var/www/onepdf-web
NGINX_LIVE=/etc/nginx/sites-available/tensoractivity.com
NGINX_NEW=/var/TensorActivity/deploy/nginx/tensoractivity.com.conf
SNIPPET=/etc/nginx/snippets/onepdf-redirects.conf
BACKUP=/etc/nginx/backup-20261008
STAMP=$(date +%Y%m%d-%H%M%S)

df -h / | tail -1
for page in index.html privacy.html privacy-policy.html guides.html sitemap.xml sw.js og/home.jpg 9bcaaed698e80a37952e547dcd133d3b.txt; do
  test -f "${WEB}/dist-staged/${page}" || { echo "dist-staged has no ${page}: build it first (README, Hosting)" >&2; exit 1; }
done
test -f "${WEB}/dist-staged-nginx/redirects.conf" || { echo "no dist-staged-nginx/redirects.conf" >&2; exit 1; }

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

echo "== nginx: the redirects"
mkdir -p "${BACKUP}"
cp -p "${NGINX_LIVE}" "${BACKUP}/tensoractivity.com.${STAMP}"
test -f "${SNIPPET}" && cp -p "${SNIPPET}" "${BACKUP}/onepdf-redirects.conf.${STAMP}"
cp "${WEB}/dist-staged-nginx/redirects.conf" "${SNIPPET}"
test -f /etc/nginx/snippets/onepdf-geo.conf && cp -p /etc/nginx/snippets/onepdf-geo.conf "${BACKUP}/onepdf-geo.conf.${STAMP}"
cp "${WEB}/dist-staged-nginx/geo.conf" /etc/nginx/snippets/onepdf-geo.conf
cp "${NGINX_NEW}" "${NGINX_LIVE}"
if ! nginx -t; then
  echo "nginx -t failed: putting the previous file back" >&2
  cp -p "${BACKUP}/tensoractivity.com.${STAMP}" "${NGINX_LIVE}"
  exit 1
fi
systemctl reload nginx
sleep 2

echo "== check: every kind of page answers, or the nginx file goes back"
# A browser that picked English: no country redirect, so every page must be 200.
for path in /onepdf/ /onepdf/merge-pdf /onepdf/edit-pdf /onepdf/faq /onepdf/guides /onepdf/es/merge-pdf /onepdf/pt; do
  code=$(curl -s -o /dev/null -w '%{http_code}' -A 'Mozilla/5.0 Chrome/130' -b onepdf_lang=en "https://tensoractivity.com${path}")
  if [ "${code}" != 200 ]; then
    echo "${path} answered ${code}: putting the previous nginx file back" >&2
    cp -p "${BACKUP}/tensoractivity.com.${STAMP}" "${NGINX_LIVE}"
    nginx -t && systemctl reload nginx
    exit 1
  fi
done
echo "every page answers"

echo "== check"
for path in /onepdf/ /onepdf/merge-pdf /onepdf/guides /onepdf/how-to-redact-a-pdf /onepdf/about /onepdf/privacy /onepdf/privacy-policy /onepdf/sitemap.xml /onepdf/og/merge-pdf.jpg /onepdf/combine-pdf /onepdf/merge-pdf.html /onepdf/index.html /onepdf/404 /onepdf/nope /robots.txt; do
  printf '%s %s %s\n' "$(curl -s -o /dev/null -w '%{http_code}' "https://tensoractivity.com${path}")" "${path}" "$(curl -s -o /dev/null -w '%{redirect_url}' "https://tensoractivity.com${path}")"
done
echo "rollback: cd ${LIVE} && mv onepdf onepdf.bad && mv onepdf.old onepdf; nginx file: ${BACKUP}/tensoractivity.com.${STAMP}"
