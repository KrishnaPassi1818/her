import { StdioServerTransport } from '@modelcontextprotocol/sdk/server/stdio.js';
import { createCodeServer } from './server.js';

async function main() {
  const server = createCodeServer();
  const transport = new StdioServerTransport();
  await server.connect(transport);
}

main().catch((err) => {
  process.stderr.write(`fam-code server fatal: ${err}\n`);
  process.exit(1);
});
