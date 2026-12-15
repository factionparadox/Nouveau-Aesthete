# Builds Nouveau Aesthete from this checkout:  makepkg -si
pkgname=nouveau-aesthete
pkgver=0.1.0
pkgrel=1
pkgdesc="Paint.net-style image editor for Linux, with adjustment layers"
arch=('x86_64' 'aarch64')
url="https://github.com/factionparadox/Nouveau-Aesthete"
license=('GPL-3.0-or-later')
depends=('gcc-libs' 'libxkbcommon' 'wayland' 'libx11' 'libxcursor' 'libxi' 'libxrandr')
optdepends=('vulkan-driver: GPU drawing through Vulkan (falls back to OpenGL without it)')
makedepends=('cargo')
options=('!debug')

build() {
  cd "$startdir"
  cargo build --release --locked
}

check() {
  cd "$startdir"
  cargo test --release --locked
}

package() {
  cd "$startdir"
  install -Dm755 target/release/nouveau-aesthete "$pkgdir/usr/bin/nouveau-aesthete"
  install -Dm644 packaging/nouveau-aesthete.desktop "$pkgdir/usr/share/applications/nouveau-aesthete.desktop"
  install -Dm644 README.md "$pkgdir/usr/share/doc/nouveau-aesthete/README.md"
}
