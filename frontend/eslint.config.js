import js from '@eslint/js'
import pluginVue from 'eslint-plugin-vue'
import globals from 'globals'
import tseslint from 'typescript-eslint'

/** Forbids a layer from importing the layers (or packages) outside of it. */
const boundary = (layer, patterns) => ({
  files: [`src/${layer}/**/*.{ts,vue}`],
  ignores: ['**/__tests__/**'],
  rules: {
    'no-restricted-imports': ['error', { patterns }],
  },
})

const outer = (...layers) => ({
  group: layers.flatMap((l) => [`**/${l}`, `**/${l}/**`]),
  message: 'Dependencies must point inwards.',
})

const packages = (...names) => ({ group: names, message: 'Keep this layer framework free.' })

export default tseslint.config(
  { ignores: ['src/adapters/http/schema.d.ts', 'dist', 'coverage', 'playwright-report', 'test-results'] },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  ...pluginVue.configs['flat/essential'],
  {
    files: ['**/*.{ts,vue}'],
    languageOptions: {
      globals: globals.browser,
      parserOptions: { parser: tseslint.parser },
    },
    rules: { 'no-undef': 'off' },
  },
  boundary('domain', [
    outer('application', 'adapters', 'ui'),
    packages('vue', 'vue-router', 'pinia', 'axios'),
  ]),
  boundary('application', [
    outer('adapters', 'ui'),
    packages('vue', 'vue-router', 'pinia', 'axios'),
  ]),
  boundary('ui', [outer('adapters'), packages('axios')]),
)
