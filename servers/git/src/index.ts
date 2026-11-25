import { StdioServerTransport } from '@modelcontextprotocol/sdk/server/stdio.js';
import { createGitServer } from './server.js';

async function main() {
  const server = createGitServer();
  const transport = new StdioServerTransport();
  await server.connect(transport);
}

main().catch((err) => {
  process.stderr.write(`fam-git server fatal: ${err}\n`);
  process.exit(1);
});
