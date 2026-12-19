#!/usr/bin/env bash
# build-deb.sh — Linux 설치본 `.deb`(dpkg-deb · FHS 레이아웃 docs/33 §2 · T-72/T-62).
#
#   packaging/linux/build-deb.sh [--skip-build] [--target x86_64-unknown-linux-gnu]
#
# 레이아웃: /usr/bin/{nexa-sql,nsql} · /usr/share/nexa-sql/Packages/ · /usr/share/applications/nexa-sql.desktop ·
#           /usr/share/icons/hicolor/<N>x<N>/apps/nexa-sql.png(16…512) · /usr/share/doc/nexa-sql/{LICENSE.md,…}
# 산출: target/packaging/linux/nexa-sql_<ver>_<amd64|arm64>.deb
# 이식 원천: ../nexa-clip/.github/workflows/release.yml "Linux 설치본(.deb)" 단계 + packaging/linux/control.
# 옛 배포판 지원(T-72 · D-590): `NSQL_ZIGBUILD=1`이면 zig 링커(cargo zigbuild)로 glibc `NSQL_GLIBC`(기본 2.28 = RHEL 8 · Debian 11 ·
#   Ubuntu 20.04) 기준 링크 — release.yml이 켠다 · 로컬 기본은 호스트 glibc(zig · cargo-zigbuild가 없어도 된다).
# 검증(설치 없이): dpkg-deb --info / --contents. 설치 스모크는 CI(sudo dpkg -i → nsql --version → dpkg -r).
source "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"

SKIP_BUILD=0
TARGET="${NSQL_LINUX_TARGET:-x86_64-unknown-linux-gnu}"
while [ $# -gt 0 ]; do
    case "$1" in
        --skip-build) SKIP_BUILD=1 ;;
        --target) shift; TARGET="$1" ;;
        *) die "알 수 없는 인자: $1" ;;
    esac
    shift
done
case "$TARGET" in aarch64-*) ARCH=arm64 ;; *) ARCH=amd64 ;; esac
have dpkg-deb || die "dpkg-deb 없음(apt-get install dpkg-dev)"

OUT="$OUT_ROOT/linux"; PKG="$OUT/deb-root"; rm -rf "$PKG"
FINAL="$OUT/nexa-sql_${VERSION}_${ARCH}.deb"
BIN="$ROOT/target/$TARGET/release"

step "빌드 (release · $TARGET)"
if [ "$SKIP_BUILD" = 0 ]; then
    if [ -n "${NSQL_ZIGBUILD:-}" ]; then
        # shellcheck disable=SC2086
        "$(cargo_bin)" zigbuild --release --locked -p nexa-sql -p nsql-cli --target "${TARGET}.${NSQL_GLIBC:-2.28}" ${NSQL_FEATURES:-}
    else
        # ★ D-350: 설치본 feature(release.yml `NSQL_FEATURES` · 비면 개발 기본). 단어 분리 의도.
        # shellcheck disable=SC2086
        "$(cargo_bin)" build --release --locked -p nexa-sql -p nsql-cli --target "$TARGET" ${NSQL_FEATURES:-}
    fi
fi
[ -x "$BIN/nexa-sql" ] && [ -x "$BIN/nsql" ] || die "산출물 없음: $BIN"

step "스테이징(FHS) → $PKG"
mkdir -p "$PKG/DEBIAN" "$PKG/usr/bin" "$PKG/usr/share/applications" "$PKG/usr/share/doc/nexa-sql" "$PKG/usr/share/nexa-sql"
install -m 0755 "$BIN/nexa-sql" "$PKG/usr/bin/nexa-sql"
install -m 0755 "$BIN/nsql" "$PKG/usr/bin/nsql"
install -m 0644 "$ROOT/packaging/linux/nexa-sql.desktop" "$PKG/usr/share/applications/nexa-sql.desktop"
# MIME(.nsql-project · docs/33 §2-4) — .sql은 shared-mime-info의 application/sql.
mkdir -p "$PKG/usr/share/mime/packages"
install -m 0644 "$ROOT/packaging/linux/nexa-sql.xml" "$PKG/usr/share/mime/packages/nexa-sql.xml"
for n in 16 24 32 48 64 128 256 512; do
    d="$PKG/usr/share/icons/hicolor/${n}x${n}/apps"; mkdir -p "$d"
    install -m 0644 "$BRANDING/png/nexa-sql-$n.png" "$d/nexa-sql.png"
done
# 공통(라이선스·README·THIRD-PARTY-NOTICES·Packages) → /usr/share/nexa-sql · 문서는 /usr/share/doc 규약 자리에도.
stage_common "$PKG/usr/share/nexa-sql"
for f in LICENSE.md LICENSE.ko.md README.md THIRD-PARTY-NOTICES.txt; do mv "$PKG/usr/share/nexa-sql/$f" "$PKG/usr/share/doc/nexa-sql/$f"; done
# Debian 정책: /usr/share/doc/<pkg>/copyright
{ echo "Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/"; echo "Upstream-Name: nexa-sql"; echo "Source: $HOMEPAGE"; echo;
  echo "Files: *"; echo "Copyright: 2026 SosomLab"; echo "License: PolyForm-Noncommercial-1.0.0"; echo " See LICENSE.md in this directory."; } > "$PKG/usr/share/doc/nexa-sql/copyright"
size_kb=$(du -sk "$PKG/usr" | cut -f1)
sed -e "s/@VERSION@/$VERSION/g" -e "s/@ARCH@/$ARCH/g" -e "s/@SIZE@/$size_kb/g" "$ROOT/packaging/linux/control" > "$PKG/DEBIAN/control"
# 설치 후 아이콘·데스크톱 캐시 갱신(없으면 무시).
cat > "$PKG/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor 2>/dev/null || true
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q /usr/share/applications 2>/dev/null || true
command -v update-mime-database >/dev/null 2>&1 && update-mime-database /usr/share/mime >/dev/null 2>&1 || true
exit 0
EOF
cp "$PKG/DEBIAN/postinst" "$PKG/DEBIAN/postrm"; chmod 0755 "$PKG/DEBIAN/postinst" "$PKG/DEBIAN/postrm"

step "dpkg-deb --build"
mkdir -p "$OUT"; rm -f "$FINAL"
# ★ 압축(12-20 · docs/129 §4-4): xz 최고 단계로 고정 — Ubuntu의 dpkg-deb 기본은 zstd(옛 Debian · dpkg < 1.21.18은 못 읽는다).
#   실측(v0.14.0 amd64) = 15,274,898 → ≈11.6 MB(−24 %) · xz는 모든 dpkg가 읽는다.
dpkg-deb -Zxz -z9 -Sextreme --build --root-owner-group "$PKG" "$FINAL" >/dev/null
note "$(basename "$FINAL") $(du -h "$FINAL" | cut -f1) · sha256 $(sha256_of "$FINAL")"

step "검증(설치 없이)"
dpkg-deb --info "$FINAL" | sed -n '1,6p' | sed 's/^/    /'
dpkg-deb --contents "$FINAL" | grep -E 'usr/bin/(nexa-sql|nsql)$|nexa-sql.desktop$|mime/packages/nexa-sql.xml$|256x256/apps/nexa-sql.png$' | awk '{print "    " $NF}'
echo "DEB=$FINAL"
