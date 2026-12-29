/** Assistants that reach a hosted Konto over the internet, at its address `/mcp`. */
export const mcpAddress = (site: { url: string }) => `${site.url.replace(/\/$/, '')}/mcp`;

/** Opens Claude with the form filled in; the person still confirms it there. */
export const claudeLink = (address: string) =>
  `https://claude.ai/customize/connectors?modal=add-custom-connector&connectorName=${encodeURIComponent('Maravilla Konto')}&connectorUrl=${encodeURIComponent(address)}`;

/** ChatGPT has no link that fills in a server of one's own, so people paste the address there. */
export const CHATGPT_LINK = 'https://chatgpt.com/plugins';
