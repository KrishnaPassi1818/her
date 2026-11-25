import fs from 'node:fs';
import path from 'node:path';

export interface ProjectInstructionFile {
  path: string;
  filename: 'FAM.md' | 'AGENTS.md';
  content: string;
}

export interface SkillDefinition {
  name: string;
  description: string;
  path: string;
  content: string;
}

/**
 * Loads hierarchical FAM.md and AGENTS.md from startDir up to filesystem root
 * (nearest directory takes precedence when ordered).
 */
export function loadProjectInstructions(startDir: string = process.cwd()): ProjectInstructionFile[] {
  const found: ProjectInstructionFile[] = [];
  let current = path.resolve(startDir);

  while (true) {
    for (const filename of ['FAM.md', 'AGENTS.md'] as const) {
      const candidate = path.join(current, filename);
      if (fs.existsSync(candidate)) {
        found.push({
          path: candidate,
          filename,
          content: fs.readFileSync(candidate, 'utf8'),
        });
      }
    }
    const parent = path.dirname(current);
    if (parent === current) break;
    current = parent;
  }

  return found;
}

/**
 * Loads skills from `.fam/skills/<name>/SKILL.md` with YAML frontmatter.
 */
export function loadSkills(projectDir: string = process.cwd()): SkillDefinition[] {
  const skillsDir = path.join(path.resolve(projectDir), '.fam', 'skills');
  if (!fs.existsSync(skillsDir)) return [];

  const skills: SkillDefinition[] = [];
  for (const entry of fs.readdirSync(skillsDir, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const skillPath = path.join(skillsDir, entry.name, 'SKILL.md');
    if (!fs.existsSync(skillPath)) continue;
    const raw = fs.readFileSync(skillPath, 'utf8');
    const fmMatch = raw.match(/^---\n([\s\S]*?)\n---\n([\s\S]*)$/);
    let name = entry.name;
    let description = '';
    let body = raw;
    if (fmMatch) {
      const fm = fmMatch[1] ?? '';
      body = (fmMatch[2] ?? '').trim();
      const nameLine = fm.match(/^name:\s*(.+)$/m);
      const descLine = fm.match(/^description:\s*(.+)$/m);
      if (nameLine?.[1]) name = nameLine[1].trim();
      if (descLine?.[1]) description = descLine[1].trim();
    }
    skills.push({ name, description, path: skillPath, content: body });
  }
  return skills;
}

/**
 * Loads custom slash commands from `.fam/commands/*.md` and expands $ARGUMENTS.
 */
export function resolveCustomSlashCommand(
  commandName: string,
  argsText: string,
  projectDir: string = process.cwd(),
): string | null {
  const cleanName = commandName.replace(/^\//, '').replace(/[^a-zA-Z0-9_-]/g, '');
  const cmdPath = path.join(path.resolve(projectDir), '.fam', 'commands', `${cleanName}.md`);
  if (!fs.existsSync(cmdPath)) return null;
  const template = fs.readFileSync(cmdPath, 'utf8');
  return template.replace(/\$ARGUMENTS/g, argsText);
}
