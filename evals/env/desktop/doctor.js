import { execFileSync } from 'node:child_process';
const REQUIRED_BINARIES = ['Xvfb', 'xdotool', 'wmctrl', 'xclip', 'tesseract', 'chromium'];
export function checkDesktopEvalEnv() {
    const available = {};
    const missing = [];
    for (const bin of REQUIRED_BINARIES) {
        try {
            execFileSync('which', [bin], { stdio: 'ignore' });
            available[bin] = true;
        }
        catch {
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
//# sourceMappingURL=doctor.js.map