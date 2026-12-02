#!/usr/bin/env bash
# ============================================================================
# ATLAS HUD - Script Build Pacchetti Linux (.deb + .rpm)
# Costruisce il pacchetto Debian/Ubuntu (`.deb` via `dpkg-deb`) e RedHat/Fedora
# (`.rpm` via `rpmbuild`) a partire dal bundle in `dists/linux/Atlas`.
# Passare `--skip-prepare` quando `build_linux.sh` e gia stato eseguito.
# ============================================================================
set -euo pipefail

cd "$(dirname "$0")"
ROOT_DIR="$(pwd)"
VER="${1:-}"
SKIP_PREPARE="${2:-}"

# === 1. Risoluzione Versione & Preparazione Staging Linux ===
if ! command -v node >/dev/null 2>&1; then
  echo "[ERRORE] Node.js non trovato nel PATH." >&2
  exit 1
fi

if [ -z "$VER" ] && [ -f "$ROOT_DIR/package.json" ]; then
  VER="$(node -e "console.log(JSON.parse(require('fs').readFileSync('package.json','utf8')).version || '1.0.0')")"
fi
VER="${VER:-1.0.0}"
PKG_VER="${VER%%-*}"

if [ "$SKIP_PREPARE" != "--skip-prepare" ]; then
  # Prepara i file dell'applicazione in dists/linux/Atlas senza creare .tar.gz
  chmod +x "$ROOT_DIR/build_linux.sh"
  "$ROOT_DIR/build_linux.sh" "$VER" --skip-tar
fi

DIST_DIR="$ROOT_DIR/dists/linux"
APP_SRC="$DIST_DIR/Atlas"
if [ ! -d "$APP_SRC" ]; then
  echo "[ERRORE] Cartella sorgente non trovata: $APP_SRC" >&2
  exit 1
fi

# === 2. Costruzione Pacchetto .deb (Debian / Ubuntu / Mint) ===
# 1. Pacchetto .deb (Debian / Ubuntu / Mint)
if ! command -v dpkg-deb >/dev/null 2>&1; then
  echo "[ERRORE] dpkg-deb non trovato." >&2
  exit 1
fi

DEB_STAGE="$ROOT_DIR/build_deb_tmp"
rm -rf "$DEB_STAGE"
mkdir -p "$DEB_STAGE/DEBIAN" \
  "$DEB_STAGE/opt/atlas" \
  "$DEB_STAGE/usr/bin" \
  "$DEB_STAGE/usr/share/applications" \
  "$DEB_STAGE/usr/share/icons/hicolor/512x512/apps" \
  "$DEB_STAGE/usr/share/icons/hicolor/scalable/apps"

cp -R "$APP_SRC"/* "$DEB_STAGE/opt/atlas/"
rm -f "$DEB_STAGE/opt/atlas/avvia_atlas.sh"

cat <<'EOF' > "$DEB_STAGE/usr/bin/atlas"
#!/usr/bin/env bash
export ATLAS_DATA_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/atlas"
mkdir -p "$ATLAS_DATA_DIR"

if [ ! -f "$ATLAS_DATA_DIR/.env" ] && [ -f "/opt/atlas/.env.example" ]; then
  cp "/opt/atlas/.env.example" "$ATLAS_DATA_DIR/.env"
  echo "[AVVISO] Creato $ATLAS_DATA_DIR/.env da .env.example. Inserisci la tua GEMINI_API_KEY!"
fi

cd /opt/atlas || exit 1
(
  for _ in $(seq 1 40); do
    if /opt/atlas/node -e "fetch('http://127.0.0.1:3000/api/settings').then(r => process.exit(r.status === 200 ? 0 : 1)).catch(() => process.exit(1))" >/dev/null 2>&1; then
      if command -v xdg-open >/dev/null 2>&1; then
        xdg-open "http://localhost:3000" >/dev/null 2>&1 &
      elif command -v gio >/dev/null 2>&1; then
        gio open "http://localhost:3000" >/dev/null 2>&1 &
      elif command -v sensible-browser >/dev/null 2>&1; then
        sensible-browser "http://localhost:3000" >/dev/null 2>&1 &
      fi
      break
    fi
    sleep 0.25
  done
) &

export ATLAS_MANAGED_RESTART=1
while true; do
  /opt/atlas/node /opt/atlas/server.ts
  EXIT_CODE=$?
  if [ "$EXIT_CODE" -eq 75 ]; then
    echo
    echo "[RIAVVIO] Riavvio del server ATLAS in corso..."
    continue
  fi
  exit "$EXIT_CODE"
done
EOF
chmod 755 "$DEB_STAGE/usr/bin/atlas"

cat <<'EOF' > "$DEB_STAGE/usr/share/applications/atlas.desktop"
[Desktop Entry]
Type=Application
Name=ATLAS
Comment=Assistente Personale HUD
Exec=/usr/bin/atlas
Icon=atlas
Terminal=false
Categories=Utility;Network;
StartupNotify=true
EOF
chmod 644 "$DEB_STAGE/usr/share/applications/atlas.desktop"

if [ -f "$ROOT_DIR/static/icon-512.png" ]; then
  cp "$ROOT_DIR/static/icon-512.png" "$DEB_STAGE/usr/share/icons/hicolor/512x512/apps/atlas.png"
  chmod 644 "$DEB_STAGE/usr/share/icons/hicolor/512x512/apps/atlas.png"
fi
if [ -f "$ROOT_DIR/static/icon.svg" ]; then
  cp "$ROOT_DIR/static/icon.svg" "$DEB_STAGE/usr/share/icons/hicolor/scalable/apps/atlas.svg"
  chmod 644 "$DEB_STAGE/usr/share/icons/hicolor/scalable/apps/atlas.svg"
fi

cat <<EOF > "$DEB_STAGE/DEBIAN/control"
Package: atlas
Version: ${PKG_VER}
Section: utils
Priority: optional
Architecture: amd64
Maintainer: ATLAS <noreply@atlas.local>
Description: ATLAS - Assistente personale HUD desktop e web
 Assistente digitale personale con interfaccia HUD e backend Node.js integrato.
EOF
chmod 644 "$DEB_STAGE/DEBIAN/control"

DEB_OUT="$DIST_DIR/Atlas-Linux-v${VER}-amd64.deb"
rm -f "$DEB_OUT"
dpkg-deb -Zxz -z2 --build --root-owner-group "$DEB_STAGE" "$DEB_OUT"
rm -rf "$DEB_STAGE"
echo "LINUX_DEB_OK: $DEB_OUT"

# === 3. Costruzione Pacchetto .rpm (Fedora / RHEL / openSUSE) ===
# 2. Pacchetto .rpm (Fedora / RHEL / openSUSE)
if ! command -v rpmbuild >/dev/null 2>&1; then
  echo "[ERRORE] rpmbuild non trovato. Installa il pacchetto rpm (es. sudo apt-get install -y rpm)." >&2
  exit 1
fi

RPM_TOPDIR="$ROOT_DIR/build_rpm_tmp"
rm -rf "$RPM_TOPDIR"
mkdir -p "$RPM_TOPDIR"/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS}

cat <<EOF > "$RPM_TOPDIR/SPECS/atlas.spec"
%define _build_id_links none
%define debug_package %{nil}
%define _binary_payload w2T.xzdio

Name:           atlas
Version:        ${PKG_VER}
Release:        1
Summary:        ATLAS - Assistente personale HUD
License:        MIT
URL:            https://github.com/marcelloschimmenti/atlas
AutoReqProv:    no

%description
Assistente digitale personale con interfaccia HUD e backend Node.js integrato.

%install
mkdir -p %{buildroot}/opt/atlas
mkdir -p %{buildroot}/usr/bin
mkdir -p %{buildroot}/usr/share/applications
mkdir -p %{buildroot}/usr/share/icons/hicolor/512x512/apps
mkdir -p %{buildroot}/usr/share/icons/hicolor/scalable/apps

cp -a "${APP_SRC}/." %{buildroot}/opt/atlas/
rm -f %{buildroot}/opt/atlas/avvia_atlas.sh

cat <<'LAUNCHER_EOF' > %{buildroot}/usr/bin/atlas
#!/usr/bin/env bash
export ATLAS_DATA_DIR="\${XDG_CONFIG_HOME:-\$HOME/.config}/atlas"
mkdir -p "\$ATLAS_DATA_DIR"

if [ ! -f "\$ATLAS_DATA_DIR/.env" ] && [ -f "/opt/atlas/.env.example" ]; then
  cp "/opt/atlas/.env.example" "\$ATLAS_DATA_DIR/.env"
  echo "[AVVISO] Creato \$ATLAS_DATA_DIR/.env da .env.example. Inserisci la tua GEMINI_API_KEY!"
fi

cd /opt/atlas || exit 1
(
  for _ in \$(seq 1 40); do
    if /opt/atlas/node -e "fetch('http://127.0.0.1:3000/api/settings').then(r => process.exit(r.status === 200 ? 0 : 1)).catch(() => process.exit(1))" >/dev/null 2>&1; then
      if command -v xdg-open >/dev/null 2>&1; then
        xdg-open "http://localhost:3000" >/dev/null 2>&1 &
      elif command -v gio >/dev/null 2>&1; then
        gio open "http://localhost:3000" >/dev/null 2>&1 &
      elif command -v sensible-browser >/dev/null 2>&1; then
        sensible-browser "http://localhost:3000" >/dev/null 2>&1 &
      fi
      break
    fi
    sleep 0.25
  done
) &

export ATLAS_MANAGED_RESTART=1
while true; do
  /opt/atlas/node /opt/atlas/server.ts
  EXIT_CODE=\$?
  if [ "\$EXIT_CODE" -eq 75 ]; then
    echo
    echo "[RIAVVIO] Riavvio del server ATLAS in corso..."
    continue
  fi
  exit "\$EXIT_CODE"
done
LAUNCHER_EOF
chmod 755 %{buildroot}/usr/bin/atlas

cat <<'DESKTOP_EOF' > %{buildroot}/usr/share/applications/atlas.desktop
[Desktop Entry]
Type=Application
Name=ATLAS
Comment=Assistente Personale HUD
Exec=/usr/bin/atlas
Icon=atlas
Terminal=false
Categories=Utility;Network;
StartupNotify=true
DESKTOP_EOF
chmod 644 %{buildroot}/usr/share/applications/atlas.desktop

if [ -f "${ROOT_DIR}/static/icon-512.png" ]; then
  cp "${ROOT_DIR}/static/icon-512.png" %{buildroot}/usr/share/icons/hicolor/512x512/apps/atlas.png
  chmod 644 %{buildroot}/usr/share/icons/hicolor/512x512/apps/atlas.png
fi
if [ -f "${ROOT_DIR}/static/icon.svg" ]; then
  cp "${ROOT_DIR}/static/icon.svg" %{buildroot}/usr/share/icons/hicolor/scalable/apps/atlas.svg
  chmod 644 %{buildroot}/usr/share/icons/hicolor/scalable/apps/atlas.svg
fi

%files
/opt/atlas
/usr/bin/atlas
/usr/share/applications/atlas.desktop
/usr/share/icons/hicolor/512x512/apps/atlas.png
/usr/share/icons/hicolor/scalable/apps/atlas.svg
EOF

rpmbuild --define "_topdir $RPM_TOPDIR" --target x86_64 -bb "$RPM_TOPDIR/SPECS/atlas.spec"
RPM_BUILT="$(find "$RPM_TOPDIR/RPMS" -name '*.rpm' -type f | head -n 1)"
if [ -z "$RPM_BUILT" ] || [ ! -f "$RPM_BUILT" ]; then
  echo "[ERRORE] Pacchetto RPM non trovato dopo rpmbuild." >&2
  exit 1
fi

RPM_OUT="$DIST_DIR/Atlas-Linux-v${VER}-x86_64.rpm"
cp "$RPM_BUILT" "$RPM_OUT"
rm -rf "$RPM_TOPDIR"
echo "LINUX_RPM_OK: $RPM_OUT"
