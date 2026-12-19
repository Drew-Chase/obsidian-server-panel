const SAFE_SHELL_WORD = /^[A-Za-z0-9_@%+=:,./-]+$/;

function shellQuote(word: string): string {
  return SAFE_SHELL_WORD.test(word) ? word : `'${word.replace(/'/g, `'\\''`)}'`;
}

export function folderName(instanceName: string, instanceId: number): string {
  return `${instanceName.replace(/[\\/\p{Cc}]/gu, "_")}-${instanceId}`;
}

export function sftpCommand(username: string, host: string, port: number, folder: string): string {
  return `sftp -P ${port} ${shellQuote(`${username}@${host}:/${folder}`)}`;
}

export function sftpUrl(username: string, host: string, port: number, folder: string): string {
  return `sftp://${encodeURIComponent(username)}@${host}:${port}/${encodeURIComponent(folder)}`;
}
