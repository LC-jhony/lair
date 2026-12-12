import js from '@eslint/js'
import globals from 'globals'
import reactHooks from 'eslint-plugin-react-hooks'
import reactRefresh from 'eslint-plugin-react-refresh'
import tseslint from 'typescript-eslint'
import { defineConfig, globalIgnores } from 'eslint/config'

export default defineConfig([
  // rust-anything is a separate, gitignored checkout living inside this folder.
  globalIgnores(['dist', 'rust-anything', 'src-tauri']),
  {
    files: ['**/*.{ts,tsx}'],
    extends: [
      js.configs.recommended,
      tseslint.configs.recommended,
      reactHooks.configs.flat.recommended,
      reactRefresh.configs.vite,
    ],
    languageOptions: {
      globals: globals.browser,
    },
    rules: {
      'react-refresh/only-export-components': 'off',
      // The hooks set state from async invoke() results inside effects on
      // purpose; refactoring them is tracked separately, so this is a warning
      // instead of a release-blocking error.
      'react-hooks/set-state-in-effect': 'warn',
    },
  },
])
