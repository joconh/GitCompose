const languages: Record<string, string> = {
  yml: 'yaml', yaml: 'yaml', json: 'json', sh: 'shell', py: 'python', js: 'javascript',
  ts: 'typescript', html: 'html', css: 'css', sql: 'sql', xml: 'xml', dockerfile: 'dockerfile',
}

export function languageForFile(name: string): string {
  const extension = name.split('.').pop()?.toLowerCase() ?? ''
  return languages[extension] ?? 'plaintext'
}
