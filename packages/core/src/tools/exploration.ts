export interface ExplorationItem {
  id: string;
  urlOrState: string;
  summary: string;
  controls?: string[];
  timestamp: string;
}

/**
 * Exploration ledger for small models: tracks visited pages/UI states,
 * detects revisits, computes unvisited frontier controls, and renders markdown reports.
 */
export class ExplorationLedger {
  private readonly items = new Map<string, ExplorationItem>();
  private readonly discoveredControls = new Set<string>();

  public add(item: Omit<ExplorationItem, 'timestamp'>): { added: boolean; revisit: boolean } {
    const revisit = this.items.has(item.urlOrState);
    if (item.controls) {
      for (const c of item.controls) {
        this.discoveredControls.add(c);
      }
    }
    this.items.set(item.urlOrState, {
      ...item,
      timestamp: new Date().toISOString(),
    });
    return { added: !revisit, revisit };
  }

  public visited(): ExplorationItem[] {
    return Array.from(this.items.values());
  }

  public frontier(): string[] {
    const visitedKeys = new Set(this.items.keys());
    return Array.from(this.discoveredControls).filter((c) => !visitedKeys.has(c));
  }

  public report(title = 'Exploration Sitemap & Feature Inventory'): string {
    const lines: string[] = [`# ${title}`, '', `Visited states: ${this.items.size}`, ''];
    for (const item of this.items.values()) {
      lines.push(`- **${item.urlOrState}**: ${item.summary}`);
    }
    const unvisited = this.frontier();
    if (unvisited.length > 0) {
      lines.push('', `## Unvisited Frontier (${unvisited.length})`);
      for (const f of unvisited.slice(0, 30)) {
        lines.push(`- ${f}`);
      }
    }
    return lines.join('\n');
  }
}

const DESTRUCTIVE_CONTROL_RE =
  /\b(delete|remove|reset|erase|format|destroy|wipe|purge|purchase|buy\s+now|pay|pay\s+now|checkout|unsubscribe|send|submit\s+payment)\b/i;

/**
 * Flags destructive, payment, or messaging controls during exploration (G5).
 */
export function isDestructiveControl(labelOrAction: string, httpMethod?: string): boolean {
  if (DESTRUCTIVE_CONTROL_RE.test(labelOrAction)) {
    return true;
  }
  const method = httpMethod?.toUpperCase();
  if (method === 'DELETE' || (method === 'POST' && /\b(delete|reset|pay|purchase)\b/i.test(labelOrAction))) {
    return true;
  }
  return false;
}

const GUARDED_WINDOW_RE =
  /\b(kitty|alacritty|foot|ghostty|gnome-terminal|konsole|xterm|wezterm|sudo|polkit|pinentry|password|authenticate|hyprlock|swaylock|xscreensaver)\b/i;

/**
 * Focus guard (§7, G4): refuses synthetic input_* / ui_act when focused window
 * is a terminal, sudo prompt, password/polkit dialog, or lock screen.
 */
export function isGuardedFocusWindow(windowTitleOrClass: string, role?: string): {
  guarded: boolean;
  reason?: string;
} {
  if (role && role.toLowerCase().includes('password')) {
    return { guarded: true, reason: `Focused element has password role (${role})` };
  }
  if (GUARDED_WINDOW_RE.test(windowTitleOrClass)) {
    return {
      guarded: true,
      reason: `Focus guard blocked synthetic input to guarded window: ${windowTitleOrClass}`,
    };
  }
  return { guarded: false };
}
