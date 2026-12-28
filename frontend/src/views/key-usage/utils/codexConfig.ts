import { getStaticTOMLValue, parseTOML } from 'toml-eslint-parser'

export type CommandPlatform = 'windows' | 'macos'

// 只解析页面自己的模板。用户文件交给 Codex 原生批量写入，逐个叶子键更新。
function buildRequest(template: string) {
  const edits: { keyPath: string, value: string | boolean, mergeStrategy: 'replace' }[] = []
  function visit(value: unknown, path: string[]) {
    if (typeof value === 'boolean' || typeof value === 'string') {
      edits.push({
        keyPath: path.join('.'),
        value,
        mergeStrategy: 'replace',
      })
      return
    }
    if (!value || typeof value !== 'object' || Array.isArray(value))
      throw new Error('Unsupported Codex setting')
    for (const [key, child] of Object.entries(value))
      visit(child, [...path, key])
  }
  visit(getStaticTOMLValue(parseTOML(template)), [])
  // 两种终端都用单引号传数据。转义单引号和非 ASCII，兼容 Windows PowerShell 5.1。
  return JSON.stringify({
    id: 2,
    method: 'config/batchWrite',
    params: { edits },
  })
    .replace(/['\u0080-\uFFFF]/g, char => `\\u${char.charCodeAt(0).toString(16).padStart(4, '0')}`)
}

const initialize = '{"id":1,"method":"initialize","params":{"clientInfo":{"name":"cpr","version":"1"}}}'
const ready = '{"method":"initialized"}'

// 收到写入响应再关闭标准输入，避免管道提前结束导致 Codex 丢弃尚未处理的请求。
function windowsCommand(request: string) {
  return [
    '& {',
    '$ErrorActionPreference=\'Stop\';',
    '$dir=if($env:CODEX_HOME){$env:CODEX_HOME}else{Join-Path $HOME \'.codex\'};',
    '$file=Join-Path $dir \'config.toml\';',
    '$cli=Get-Command codex.exe,codex.cmd -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1;',
    'if(!$cli){throw \'Codex CLI not found\'};',
    '$null=[IO.Directory]::CreateDirectory($dir);',
    'if(Test-Path -LiteralPath $file){$bak=$file+\'.bak.\'+[guid]::NewGuid().ToString(\'N\'); [IO.File]::Copy($file,$bak); Write-Host Backup: $bak};',
    '$p=New-Object System.Diagnostics.Process;',
    '$s=$p.StartInfo;',
    '$s.FileName=$cli.Source;',
    `if($cli.Extension -eq '.cmd'){$s.FileName=$env:ComSpec; $s.Arguments='/d /s /c ""'+$cli.Source+'" app-server"'}else{$s.Arguments='app-server'};`,
    '$s.UseShellExecute=$false; $s.RedirectStandardInput=$true; $s.RedirectStandardOutput=$true;',
    '$started=$false; try {',
    '$started=$p.Start();',
    `$p.StandardInput.WriteLine('${initialize}');`,
    `$p.StandardInput.WriteLine('${ready}');`,
    `$p.StandardInput.WriteLine('${request}');`,
    'while($true){$line=$p.StandardOutput.ReadLineAsync();',
    'if(!$line.Wait(30000) -or !$line.Result){throw \'No Codex response\'};',
    '$r=$line.Result | ConvertFrom-Json;',
    'if($r.error){throw \'Codex rejected the configuration\'};',
    'if($r.id -eq 2){if($r.result.status -notin \'ok\',\'okOverridden\'){throw \'Update failed\'}; Write-Host $r.result.status $file; break}}',
    '} finally {if($started){$p.StandardInput.Close(); if(!$p.WaitForExit(3000)){$p.Kill()}}; $p.Dispose()}',
    '}',
  ].join(' ')
}

function macCommand(request: string) {
  // macOS 自带的 Perl 负责双向管道，配置只经标准输入传给子进程。
  const script = [
    'use strict; umask 0077;',
    'my $dir=$ENV{CODEX_HOME} || "$ENV{HOME}/.codex"; my $file="$dir/config.toml";',
    'File::Path::make_path($dir) unless -d $dir;',
    'if(-e $file){my $bak="$file.bak.".time.".$$"; die "Backup failed" if -e $bak || !copy($file,$bak); print "Backup: $bak\\n"}',
    'my $pid=open2(my $out,my $in,"codex","app-server");',
    'alarm 30; while(<STDIN>){print $in $_ or die "Codex input failed"}',
    'while(<$out>){my $r=decode_json($_); die "Codex rejected the configuration" if $r->{error};',
    'next unless $r->{id}==2; my $status=$r->{result}{status};',
    'die "Update failed" unless $status eq "ok" || $status eq "okOverridden";',
    'close $in; print "$status $file\\n"; exit 0} die "No Codex response";',
  ].join(' ')
  return `printf '%s\\n' '${initialize}' '${ready}' '${request}' | /usr/bin/perl -MIPC::Open2 -MJSON::PP -MFile::Copy -MFile::Path -e '${script}'`
}

export function buildConfigCommand(template: string, platform: CommandPlatform) {
  const request = buildRequest(template)
  return platform === 'windows'
    ? windowsCommand(request)
    : macCommand(request)
}
