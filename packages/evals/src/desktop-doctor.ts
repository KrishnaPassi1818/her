import { execFileSync } from 'node:child_process';

export interface DesktopEnvStatus {
  ready: boolean;
  available: Record<string, boolean>;
  missing: string[];
}

const REQUIRED_BINARIES = ['Xvfb', 'xdotool', 'wmctrl', 'xclip', 'tesseract', 'chromium'];

export function checkDesktopEvalEnv(): DesktopEnvStatus {
  const available: Record<string, boolean> = {};
  const missing: string[] = [];

  for (const bin of REQUIRED_BINARIES) {
    try {
      execFileSync('which', [bin], { stdio: 'ignore' });
      available[bin] = true;
    } catch {
      available[bin] = false;
      missing.push(bin);
    }
  }

  return {
    ready: missing.length === 0,
    available,
    missing,
  };
}
