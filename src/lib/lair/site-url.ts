import type { LairConfig } from "./types"

type Ports = Pick<LairConfig, "httpPort" | "httpsPort">

/**
 * The address a site answers on, with its port when it isn't the scheme's
 * default (443 for HTTPS, 80 for HTTP).
 */
export function siteUrl(
  address: string,
  config: Ports,
  secure = true
): string {
  const port = secure ? config.httpsPort : config.httpPort
  const isDefault = secure ? port === 443 : port === 80

  return `${secure ? "https" : "http"}://${address}${isDefault ? "" : `:${port}`}`
}
