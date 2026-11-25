export interface A11yAuditNode {
  tag: string;
  role?: string;
  name?: string;
  alt?: string;
  level?: number;
  href?: string;
}

export interface A11yIssue {
  rule: 'unlabeled-control' | 'missing-alt' | 'empty-link' | 'heading-order';
  detail: string;
}

/**
 * Deterministic rule-based accessibility audit (I5) over extracted DOM nodes.
 */
export function runA11yAudit(nodes: A11yAuditNode[]): A11yIssue[] {
  const issues: A11yIssue[] = [];
  let prevHeadingLevel = 0;

  for (const node of nodes) {
    const tag = node.tag.toLowerCase();
    const label = (node.name ?? '').trim();

    if ((tag === 'button' || tag === 'input' || tag === 'select' || node.role === 'button') && !label) {
      issues.push({ rule: 'unlabeled-control', detail: `<${tag}> missing accessible name/label` });
    }
    if (tag === 'img' && (node.alt === undefined || node.alt.trim() === '')) {
      issues.push({ rule: 'missing-alt', detail: '<img> missing non-empty alt attribute' });
    }
    if (tag === 'a' && !label) {
      issues.push({ rule: 'empty-link', detail: `<a href="${node.href ?? ''}"> has empty link text` });
    }
    if (/^h[1-6]$/.test(tag) || typeof node.level === 'number') {
      const level = node.level ?? Number(tag.slice(1));
      if (prevHeadingLevel > 0 && level > prevHeadingLevel + 1) {
        issues.push({
          rule: 'heading-order',
          detail: `Heading level skipped from h${prevHeadingLevel} to h${level}`,
        });
      }
      prevHeadingLevel = level;
    }
  }

  return issues;
}

export interface CdpTarget {
  id: string;
  title: string;
  url: string;
  type: string;
  webSocketDebuggerUrl?: string;
}

/**
 * Connects to a GUI Chromium/Firefox remote-debugging endpoint (browser.connect / I1)
 * and lists open targets via CDP HTTP JSON API.
 */
export async function connectCdpTargets(cdpUrl: string): Promise<CdpTarget[]> {
  const base = cdpUrl.replace(/\/$/, '');
  const res = await fetch(`${base}/json/list`);
  if (!res.ok) {
    throw new Error(`CDP connection failed at ${base}: HTTP ${res.status}`);
  }
  return (await res.json()) as CdpTarget[];
}
