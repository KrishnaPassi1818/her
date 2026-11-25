import { execFileSync } from 'node:child_process';

/**
 * Resolve an API key from process.env first, falling back to OS keyring
 * (`secret-tool` on Linux) when available. Never throws on missing keyring tools.
 */
export function resolveApiKey(envVarName: string, keyringAccount?: string): string {
  const fromEnv = process.env[envVarName];
  if (fromEnv && fromEnv.trim().length > 0) {
    return fromEnv.trim();
  }

  if (process.platform === 'linux' && keyringAccount) {
    try {
      const out = execFileSync(
        'secret-tool',
        ['lookup', 'service', 'fam', 'account', keyringAccount],
        { encoding: 'utf8', timeout: 1500, stdio: ['ignore', 'pipe', 'ignore'] },
      );
      if (out && out.trim().length > 0) {
        return out.trim();
      }
    } catch {
      // secret-tool not installed or entry not found
    }
  }

  return '';
}
