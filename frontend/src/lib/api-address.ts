import { activeKonto, hostedKonto } from './cloud';
import { isTauri } from './platform';
import { mcpAddress } from './webAssistants';

/**
 * Where other programs reach this Konto. The desktop app itself talks to a
 * hosted one through a relay whose address is of no use to anybody else.
 */
function origin(): string {
  return isTauri() ? (activeKonto()?.url ?? '') : window.location.origin;
}

export const apiAddress = () => `${origin()}/api/v1`;

export const apiReference = () => `${origin()}/api-docs/`;

/** For assistants. A hosted Konto also lets them sign in there; elsewhere they need a key. */
export function assistantAddress(): string {
  const site = hostedKonto();
  return site ? mcpAddress(site) : `${apiAddress()}/mcp`;
}
