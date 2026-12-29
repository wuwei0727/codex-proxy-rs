#!/usr/bin/env bash
set -Eeuo pipefail
umask 0077

# codex-proxy-rs 一键安装脚本。
# 新安装使用同一个 Release 的 compose.yaml 与 config.example.yaml；
# 已存在 deploy/config.yaml 时保留整套部署文件，不执行版本升级。

REPO="wuwei0727/codex-proxy-rs"
CPR_RELEASE_TAG="${CPR_RELEASE_TAG:-}"
INSTALL_DIR="${INSTALL_DIR:-$PWD/codex-proxy-rs}"
DEPLOY_DIR="${INSTALL_DIR}/deploy"
RUNTIME_DIR="${INSTALL_DIR}/.runtime"

CONFIG_EXAMPLE="${DEPLOY_DIR}/config.example.yaml"
CONFIG_FILE="${DEPLOY_DIR}/config.yaml"
COMPOSE_FILE="${DEPLOY_DIR}/compose.yaml"

ADMIN_PASSWORD="${ADMIN_PASSWORD:-}"

GREEN='\033[1;32m'
YELLOW='\033[1;33m'
RED='\033[1;31m'
CYAN='\033[1;36m'
NC='\033[0m'

log() {
  printf '%b[+]%b %s\n' "$GREEN" "$NC" "$*"
}

info() {
  printf '%b[*]%b %s\n' "$CYAN" "$NC" "$*"
}

warn() {
  printf '%b[!]%b %s\n' "$YELLOW" "$NC" "$*" >&2
}

die() {
  printf '%b[x]%b %s\n' "$RED" "$NC" "$*" >&2
  exit 1
}

on_error() {
  local code=$?

  printf '\n' >&2
  warn "部署失败，退出码：${code}"
  warn "安装目录已保留：${INSTALL_DIR}"
  if [[ -f "$COMPOSE_FILE" ]]; then
    warn "可执行以下命令查看状态："
    printf '    cd %q && docker compose -f deploy/compose.yaml ps\n' "$INSTALL_DIR" >&2
    printf '    cd %q && docker compose -f deploy/compose.yaml logs --tail=200\n' "$INSTALL_DIR" >&2
  fi
  exit "$code"
}
trap on_error ERR

need_cmd() {
  command -v "$1" >/dev/null 2>&1 || die "缺少命令：$1"
}

run_root() {
  if [[ "$(id -u)" -eq 0 ]]; then
    "$@"
  elif command -v sudo >/dev/null 2>&1; then
    sudo "$@"
  else
    die "该步骤需要 root 权限，但系统没有 sudo；请使用 root 用户运行。"
  fi
}

prepare_install_dir() {
  if ! mkdir -p -- "$INSTALL_DIR" 2>/dev/null; then
    run_root install -d -m 0750 -o "$(id -u)" -g "$(id -g)" -- "$INSTALL_DIR"
  fi
  mkdir -p -- "$DEPLOY_DIR"
}

resolve_release_tag() {
  local release_url

  if [[ -z "$CPR_RELEASE_TAG" ]]; then
    release_url="$(curl -fsSL -o /dev/null -w '%{url_effective}' \
      "https://github.com/${REPO}/releases/latest" 2>/dev/null || true)"
    CPR_RELEASE_TAG="${release_url%/}"
    CPR_RELEASE_TAG="${CPR_RELEASE_TAG##*/}"
  fi

  if [[ ! "$CPR_RELEASE_TAG" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?$ ]]; then
    CPR_RELEASE_TAG=""
  fi
}

download() {
  local url="$1"
  local output="$2"

  curl \
    --fail \
    --location \
    --silent \
    --show-error \
    --retry 3 \
    --connect-timeout 15 \
    "$url" \
    --output "$output"
}

download_management_scripts() {
  local staging base_url
  staging=$(mktemp -d "${DEPLOY_DIR}/.cpr-scripts.XXXXXX") || return
  for base_url; do
    if download "${base_url}/cpr.sh" "${staging}/cpr.sh" 2>/dev/null &&
       download "${base_url}/rolling_update.py" "${staging}/rolling_update.py" 2>/dev/null &&
       [[ -s "${staging}/cpr.sh" && -s "${staging}/rolling_update.py" ]]; then
      mv -- "${staging}/cpr.sh" "${staging}/rolling_update.py" "$DEPLOY_DIR" || break
      rmdir -- "$staging"
      return 0
    fi
  done
  rm -f -- "${staging}/cpr.sh" "${staging}/rolling_update.py"
  rmdir -- "$staging"
  return 1
}

download_release_files() {
  local base_url

  resolve_release_tag
  if [[ -n "$CPR_RELEASE_TAG" ]]; then
    base_url="https://github.com/${REPO}/releases/download/${CPR_RELEASE_TAG}"
    log "下载 ${CPR_RELEASE_TAG} compose.yaml"
    if download "${base_url}/compose.yaml" "$COMPOSE_FILE" 2>/dev/null && \
       download "${base_url}/config.example.yaml" "$CONFIG_EXAMPLE" 2>/dev/null; then
      if grep -q '^name: codex-proxy-rs$' "$COMPOSE_FILE" 2>/dev/null && \
         grep -q '^schema_version:' "$CONFIG_EXAMPLE" 2>/dev/null; then
        download_management_scripts "$base_url" "https://raw.githubusercontent.com/${REPO}/${CPR_RELEASE_TAG}/deploy" || true
        return 0
      fi
    fi
  fi

  # 无 Release 时回退到 main 分支获取最新部署配置
  base_url="https://raw.githubusercontent.com/${REPO}/main/deploy"
  log "从 main 分支下载部署配置 compose.yaml"
  download "${base_url}/compose.yaml" "$COMPOSE_FILE"
  log "从 main 分支下载配置模板 config.example.yaml"
  download "${base_url}/config.example.yaml" "$CONFIG_EXAMPLE"
  download_management_scripts "$base_url" || true

  grep -q '^name: codex-proxy-rs$' "$COMPOSE_FILE" \
    || die "下载到的 compose.yaml 内容异常。"
  grep -q '^schema_version:' "$CONFIG_EXAMPLE" \
    || die "下载到的 config.example.yaml 内容异常。"
}

install_cpr_shortcut() {
  local target="/usr/local/bin/cpr"
  local cpr_src="${DEPLOY_DIR}/cpr.sh"

  if [[ ! -s "$cpr_src" || ! -s "${DEPLOY_DIR}/rolling_update.py" ]]; then
    download_management_scripts "https://raw.githubusercontent.com/${REPO}/main/deploy" || return
  fi

  log "安装快捷管理命令到 ${target}"
  run_root cp "$cpr_src" "$target" &&
    run_root sed -i "s|^INSTALL_DIR=.*|INSTALL_DIR=\"${INSTALL_DIR}\"|" "$target" &&
    run_root chmod +x "$target"
}

random_password() {
  openssl rand -hex 24
}

validate_admin_password() {
  local password="$1"
  local LC_ALL=C
  local normalized space characters
  local continuation=$'[\x80-\xbf]'

  if [[ "$password" == *'$'* ]]; then
    die 'ADMIN_PASSWORD 不能包含 $ 字符。'
  fi
  if [[ "$password" =~ [[:cntrl:]] || "$password" == *$'\xc2'[$'\x80'-$'\x9f']* ]]; then
    die "ADMIN_PASSWORD 不能包含换行或其他控制字符。"
  fi
  # 按 UTF-8 字节识别 Rust trim 使用的非 ASCII 空白，不依赖安装环境的语言设置
  # 只处理校验副本，写入的密码保留原始字符
  for space in $'\xc2\xa0' $'\xe1\x9a\x80' $'\xe2\x80[\x80-\x8a\xa8\xa9\xaf]' $'\xe2\x81\x9f' $'\xe3\x80\x80'; do
    password="${password//$space/ }"
  done
  password="${password#"${password%%[![:space:]]*}"}"
  password="${password%"${password##*[![:space:]]}"}"
  # 每个 UTF-8 字符只计首字节
  characters="${password//$continuation/}"
  if (( ${#characters} < 12 )); then
    die "ADMIN_PASSWORD 去除首尾空白后至少需要 12 个字符。"
  fi
  normalized="$(printf '%s' "$password" | tr '[:upper:]' '[:lower:]')"
  if [[ "$normalized" == "codex-proxy-rs" ]]; then
    die "ADMIN_PASSWORD 不能使用常见弱口令。"
  fi
}

yaml_single_quote() {
  local quote="'"
  local value="${1//$quote/$quote$quote}"
  printf "'%s'" "$value"
}

patch_config() {
  local postgres_password redis_password admin_password
  local postgres_count=0 redis_count=0 admin_count=0
  local line rendered=''
  local postgres_pattern="^([[:blank:]]*password:[[:blank:]]*&postgres_password[[:blank:]]*)''[[:blank:]]*$"
  local redis_pattern="^([[:blank:]]*password:[[:blank:]]*&redis_password[[:blank:]]*)''[[:blank:]]*$"
  local admin_pattern="^([[:blank:]]*default_password:[[:blank:]]*)''[[:blank:]]*$"

  postgres_password="$(yaml_single_quote "$1")"
  redis_password="$(yaml_single_quote "$2")"
  admin_password="$(yaml_single_quote "$3")"

  # 按模板中的空密码占位替换；先完整检查，再写文件，避免留下半份配置。
  while IFS= read -r line || [[ -n "$line" ]]; do
    if [[ "$line" =~ $postgres_pattern ]]; then
      line="${BASH_REMATCH[1]}${postgres_password}"
      postgres_count=$((postgres_count + 1))
    elif [[ "$line" =~ $redis_pattern ]]; then
      line="${BASH_REMATCH[1]}${redis_password}"
      redis_count=$((redis_count + 1))
    elif [[ "$line" =~ $admin_pattern ]]; then
      line="${BASH_REMATCH[1]}${admin_password}"
      admin_count=$((admin_count + 1))
    fi
    rendered+="$line"$'\n'
  done < "$CONFIG_EXAMPLE"

  if (( postgres_count != 1 || redis_count != 1 || admin_count != 1 )); then
    die "config.example.yaml 结构与安装脚本预期不一致，已停止以免生成错误配置。"
  fi
  # 重跑时以 config.yaml 存在为准，只发布完整文件，保留并发安装已写入的配置
  (
    staged="$(mktemp -- "${DEPLOY_DIR}/.config.yaml.XXXXXXXX")" || exit 1
    trap 'rm -f -- "$staged"' EXIT
    printf '%s' "$rendered" > "$staged" || exit 1
    mv -n -- "$staged" "$CONFIG_FILE" || exit 1
    [[ ! -e "$staged" ]] || die "已有 config.yaml，已保留原配置。"
  )
}

service_user_ids() {
  local service="$1"
  local user="$2"
  local uid
  local gid

  uid="$(
    cd "$INSTALL_DIR"
    docker compose -f deploy/compose.yaml run --rm --no-deps --entrypoint id "$service" -u "$user"
  )"
  gid="$(
    cd "$INSTALL_DIR"
    docker compose -f deploy/compose.yaml run --rm --no-deps --entrypoint id "$service" -g "$user"
  )"

  [[ "$uid" =~ ^[0-9]+$ ]] || die "无法读取 ${service} 容器用户 ${user} 的 UID。"
  [[ "$gid" =~ ^[0-9]+$ ]] || die "无法读取 ${service} 容器用户 ${user} 的 GID。"
  printf '%s:%s\n' "$uid" "$gid"
}

fix_runtime_permissions() {
  local postgres_ids
  local redis_ids
  local app_ids
  local app_gid

  log "读取容器用户 UID/GID"
  postgres_ids="$(service_user_ids postgres postgres)"
  redis_ids="$(service_user_ids redis redis)"
  app_ids="$(service_user_ids codex-proxy-rs cpr)"
  app_gid="${app_ids#*:}"

  info "PostgreSQL postgres = ${postgres_ids}"
  info "Redis redis         = ${redis_ids}"
  info "codex-proxy-rs cpr  = ${app_ids}"

  log "设置运行目录权限"
  run_root chown -R "$postgres_ids" -- "${RUNTIME_DIR}/postgres"
  run_root chmod 0750 -- "${RUNTIME_DIR}/postgres"
  run_root chown -R "$redis_ids" -- "${RUNTIME_DIR}/redis"
  run_root chmod 0750 -- "${RUNTIME_DIR}/redis"

  # 只设置顶层目录，保留应用创建的私有目录与文件的所有权，确保重复安装后仍可读写
  run_root chown "$(id -u):${app_gid}" -- "${RUNTIME_DIR}/data" "${RUNTIME_DIR}/logs"
  run_root chmod 0770 -- "${RUNTIME_DIR}/data" "${RUNTIME_DIR}/logs"
  run_root chown "$(id -u):${app_gid}" -- "$CONFIG_FILE"
  run_root chmod 0640 -- "$CONFIG_FILE"
}

check_health() {
  local app_address="$1"
  local status

  status="$(curl \
    --silent \
    --output /dev/null \
    --write-out '%{http_code}' \
    --max-time 10 \
    --noproxy '*' \
    "http://${app_address}/healthz" || true)"
  [[ "$status" == "204" ]]
}

main() {
  local existing_config=0 shortcut_installed=0
  local postgres_password
  local redis_password
  local app_address

  printf '\n'
  printf '%s\n' '============================================='
  printf '%s\n' ' codex-proxy-rs 一键部署'
  printf '%s\n' ' 新安装使用同一 Release 的官方部署文件'
  printf '%s\n' '============================================='
  printf '\n'

  [[ "$(uname -s)" == "Linux" ]] || die "此脚本仅支持 Linux。"
  need_cmd curl
  need_cmd docker
  need_cmd install
  need_cmd mktemp
  need_cmd openssl

  docker info >/dev/null 2>&1 \
    || die "Docker daemon 不可用；请先安装、启动 Docker，并确认当前用户可以访问。"
  docker compose version >/dev/null 2>&1 \
    || die "未检测到 Docker Compose v2；请确保 'docker compose' 可用。"

  prepare_install_dir
  if [[ -e "$CONFIG_FILE" ]]; then
    existing_config=1
    [[ -f "$COMPOSE_FILE" && -f "$CONFIG_EXAMPLE" ]] \
      || die "已有 config.yaml，但 compose.yaml 或 config.example.yaml 缺失。"
    warn "发现已有配置：${CONFIG_FILE}"
    info "将保留现有 config.yaml、compose.yaml 和 config.example.yaml，不执行版本升级。"
    if [[ -n "$ADMIN_PASSWORD" ]]; then
      warn "已有 config.yaml，因此忽略本次传入的 ADMIN_PASSWORD。"
    fi
  else
    download_release_files
    postgres_password="$(random_password)"
    redis_password="$(random_password)"
    if [[ -z "$ADMIN_PASSWORD" ]]; then
      ADMIN_PASSWORD="$(openssl rand -hex 16)"
    fi
    validate_admin_password "$ADMIN_PASSWORD"
    log "写入密码配置"
    patch_config "$postgres_password" "$redis_password" "$ADMIN_PASSWORD"
  fi

  log "创建运行目录"
  mkdir -p -- \
    "${RUNTIME_DIR}/postgres" \
    "${RUNTIME_DIR}/redis" \
    "${RUNTIME_DIR}/data" \
    "${RUNTIME_DIR}/logs"

  log "验证 Docker Compose 配置"
  (
    cd "$INSTALL_DIR"
    docker compose -f deploy/compose.yaml config --quiet
  )

  local -a up_options=(--no-build --wait)
  if [[ "$existing_config" -eq 0 ]]; then
    log "拉取容器镜像"
    (
      cd "$INSTALL_DIR"
      docker compose -f deploy/compose.yaml pull
    )
  else
    up_options+=(--no-recreate --pull never)
  fi

  fix_runtime_permissions
  if install_cpr_shortcut; then
    shortcut_installed=1
  else
    warn "安装快捷管理命令失败，可使用下面的 Compose 命令管理服务。"
  fi

  log "启动服务"
  (
    cd "$INSTALL_DIR"
    docker compose -f deploy/compose.yaml up -d "${up_options[@]}"
  )

  log "检查容器状态"
  (
    cd "$INSTALL_DIR"
    docker compose -f deploy/compose.yaml ps
  )

  app_address="$(docker compose -f "$COMPOSE_FILE" port codex-proxy-rs 8080)"
  app_address="${app_address%%$'\n'*}"
  [[ -n "$app_address" ]] || die "未找到 CPR 容器的宿主机端口。"
  info "验证健康检查接口"
  if ! check_health "$app_address"; then
    warn "Compose 已启动，但 http://${app_address}/healthz 未返回 204。"
    warn "最近日志："
    (
      cd "$INSTALL_DIR"
      docker compose -f deploy/compose.yaml logs --tail=100 codex-proxy-rs
    ) || true
    return 1
  fi

  printf '\n'
  printf '%b%s%b\n' "$GREEN" '=============================================' "$NC"
  printf '%b%s%b\n' "$GREEN" ' 部署完成' "$NC"
  printf '%b%s%b\n' "$GREEN" '=============================================' "$NC"
  printf '\n'
  printf '访问地址：      http://%s\n' "$app_address"
  printf '管理员用户名：  admin@cpr.local\n'
  if [[ "$existing_config" -eq 0 ]]; then
    printf '管理员密码：    %s\n' "$ADMIN_PASSWORD"
  else
    printf '管理员密码：    未更改\n'
  fi
  printf '安装目录：      %s\n' "$INSTALL_DIR"
  printf '配置文件：      %s\n' "$CONFIG_FILE"
  printf '\n'
  if [[ "$shortcut_installed" -eq 1 ]]; then
    printf '快捷管理命令（已安装至全局）：\n'
    printf '  cpr            输入 cpr 即可打开交互式管理菜单\n'
    printf '  cpr logs       实时查看主服务运行日志 (Ctrl+C 退出)\n'
    if command -v python3 >/dev/null 2>&1; then
      printf '  cpr update     更新到 Compose 配置指向的镜像\n'
    else
      warn "cpr update 需要 Python 3。"
    fi
    printf '  cpr restart    重启服务\n'
    printf '  cpr status     查看容器运行状态\n'
    printf '  cpr info       查看后台地址与管理员账号密码\n'
    printf '\n'
  fi
  printf '传统 Compose 命令：\n'
  printf '  cd %q && docker compose -f deploy/compose.yaml ps\n' "$INSTALL_DIR"
  printf '\n'
  if [[ "$existing_config" -eq 0 ]]; then
    printf '%b请立即保存管理员密码。%b\n' "$YELLOW" "$NC"
  fi
  printf '%b%s%b\n' "$YELLOW" \
    'Compose 默认只在本机发布应用端口；公网访问请配置 HTTPS 反向代理。' "$NC"
  printf '\n'
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  main "$@"
fi
