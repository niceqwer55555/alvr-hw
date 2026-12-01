#!/usr/bin/env bash
# alvr-hw 一键编译脚本
#
# 用法：
#   ./scripts/build.sh              # 编译 Dashboard + 离线工具（联网模式，首次需拉取依赖）
#   ./scripts/build.sh --offline    # 离线编译（使用本地已缓存的依赖，不访问网络）
#   ./scripts/build.sh --release    # 编译 release 版本
#   ./scripts/build.sh --test       # 运行游戏库单元测试
#   ./scripts/build.sh --all        # 编译并运行测试
#   ./scripts/build.sh --check-deps # 仅检查系统依赖并退出
#
# 产物：target/[release/]alvr_dashboard 与 target/[release/]alvr-steam-tool（离线游戏库工具）
#
# 离线编译前提：此前已成功联网编译过一次（依赖已缓存到 ~/.cargo），
# 且 openvr 子模块已初始化。首次使用请先联网运行一次本脚本。

set -Eeuo pipefail

# 定位仓库根目录（脚本所在目录的上一级）
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

OFFLINE=false
RELEASE=false
TEST=false
CHECK_DEPS=false

for arg in "$@"; do
  case "$arg" in
    --offline)    OFFLINE=true ;;
    --release)    RELEASE=true ;;
    --test)       TEST=true ;;
    --all)        TEST=true ;;
    --check-deps) CHECK_DEPS=true ;;
    -h|--help)
      sed -n '2,12p' "$0"
      exit 0
      ;;
    *)
      echo "未知参数: $arg（使用 --help 查看用法）" >&2
      exit 2
      ;;
  esac
done

info() { printf '\033[1;34m[build]\033[0m %s\n' "$*"; }
warn() { printf '\033[1;33m[warn]\033[0m %s\n' "$*"; }
err()  { printf '\033[1;31m[error]\033[0m %s\n' "$*" >&2; }

# ── 1. 检查 Rust 工具链 ────────────────────────────────────────────────────
check_rust() {
  if ! command -v cargo >/dev/null 2>&1; then
    err "未找到 cargo，请先安装 Rust（https://rustup.rs）"
    exit 1
  fi
  info "Rust: $(rustc --version 2>/dev/null) / Cargo: $(cargo --version 2>/dev/null)"
  # rust-toolchain.toml 指定了 1.100；若离线且该工具链未安装，回退到已安装的工具链。
  if $OFFLINE && ! rustup toolchain list 2>/dev/null | grep -q '^1\.100'; then
    local installed
    installed="$(rustup toolchain list 2>/dev/null | grep -E '^[a-z0-9.]+' | head -1 | awk '{print $1}')"
    if [ -n "${installed:-}" ]; then
      warn "离线模式下未检测到 Rust 1.100，使用已安装工具链: $installed"
      export RUSTUP_TOOLCHAIN="$installed"
    fi
  fi
}

# ── 2. 检查/初始化 openvr 子模块 ──────────────────────────────────────────
check_submodule() {
  if [ ! -f openvr/headers/openvr.h ]; then
    if $OFFLINE; then
      err "openvr 子模块缺失，离线模式无法自动拉取。请在联网环境先运行一次："
      err "    git submodule update --init --depth 1 openvr"
      exit 1
    fi
    info "初始化 openvr 子模块..."
    git submodule update --init --depth 1 openvr
  else
    info "openvr 子模块: 就绪"
  fi
}

# ── 3. 检查系统依赖（Linux）────────────────────────────────────────────────
check_system_deps() {
  if [ "$(uname -s)" != "Linux" ]; then
    info "非 Linux 系统，跳过系统依赖检查"
    return
  fi
  local missing=0
  for pkg in libpipewire-0.3 libspa-0.2 libva; do
    if ! pkg-config --exists "$pkg" 2>/dev/null; then
      warn "缺少系统库: $pkg（编译可能失败）"
      missing=1
    fi
  done
  if [ "$missing" -eq 1 ]; then
    echo
    echo "在 Debian/Ubuntu 上可用以下命令安装："
    echo "  sudo apt-get install -y build-essential pkg-config cmake nasm \\"
    echo "    libva-dev libdrm-dev libvulkan-dev libx264-dev \\"
    echo "    libasound2-dev libxrandr-dev libunwind-dev libgtk-3-dev \\"
    echo "    libpipewire-0.3-dev libspa-0.2-dev"
    echo
    if $CHECK_DEPS; then exit 1; fi
  else
    info "系统依赖: 就绪"
  fi
}

# ── 4. 执行编译 ────────────────────────────────────────────────────────────
main() {
  info "仓库目录: $ROOT_DIR"
  $OFFLINE && info "模式: 离线（使用本地 cargo 缓存）" || info "模式: 联网"

  check_rust
  check_submodule
  check_system_deps

  if $CHECK_DEPS; then
    info "依赖检查完成"
    exit 0
  fi

  # 离线模式：禁止 cargo 访问网络
  if $OFFLINE; then
    export CARGO_NET_OFFLINE=true
  fi

  local -a cargo_flags=()
  $RELEASE && cargo_flags+=(--release)

  info "编译 alvr_dashboard 与 alvr-steam-tool..."
  cargo check -p alvr_dashboard --bins "${cargo_flags[@]}"

  if $RELEASE; then
    info "构建 release 二进制..."
    cargo build -p alvr_dashboard --bins --release
    info "产物: target/release/alvr_dashboard 与 target/release/alvr-steam-tool"
  fi

  if $TEST; then
    info "运行游戏库单元测试..."
    cargo test -p alvr_dashboard --bin alvr-steam-tool game_library
  fi

  info "全部完成 ✓"
}

main "$@"
