import js from '@eslint/js';
import tseslint from 'typescript-eslint';

export default tseslint.config(
  {
    ignores: [
      '**/dist/**',
      '**/target/**',
      '**/node_modules/**',
      'docs/**',
      'prompts/**',
      'scripts/**',
      'fam-evaluation/**',
      'evaluation/**',
      '**/*.d.ts',
    ],
  },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  {
    rules: {
      '@typescript-eslint/no-unused-vars': ['warn', { argsIgnorePattern: '^_', varsIgnorePattern: '^_' }],
      '@typescript-eslint/no-explicit-any': 'error',
      'no-empty': ['error', { allowEmptyCatch: false }],
    },
  },
  {
    files: ['packages/shared/src/**/*.ts'],
    rules: {
      'no-restricted-imports': ['error', { patterns: ['@fam/*'] }],
    },
  },
  {
    files: ['packages/mcp-host/src/**/*.ts'],
    rules: {
      'no-restricted-imports': ['error', { paths: ['@fam/core', '@fam/cli', '@fam/evals'] }],
    },
  },
  {
    files: ['packages/core/src/**/*.ts'],
    rules: {
      'no-restricted-imports': ['error', { paths: ['@fam/cli', '@fam/evals'] }],
    },
  },
);

