/*
 * MinAgent native plugin ABI v1.
 *
 * Plugins are dynamic libraries (`.so` / `.dll`) exporting the symbols below.
 * All strings are UTF-8 JSON; no Rust types cross the boundary.
 *
 * Buffer protocol for minagent_plugin_invoke:
 *   - host supplies `out` / `out_cap` and a pointer to `out_len`.
 *   - plugin writes the result length to `*out_len` and:
 *       RET_OK                 -> result bytes written
 *       RET_ERROR              -> error text written
 *       RET_BUFFER_TOO_SMALL   -> nothing written; *out_len is the required size
 *       RET_UNKNOWN_TOOL       -> unknown tool name
 *       RET_INTERNAL           -> panic / internal failure
 *   - host retries with a larger buffer when RET_BUFFER_TOO_SMALL is returned.
 */
#ifndef MINAGENT_PLUGIN_H
#define MINAGENT_PLUGIN_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define MINAGENT_PLUGIN_ABI 1u

#define MINAGENT_RET_OK 0
#define MINAGENT_RET_ERROR 1
#define MINAGENT_RET_BUFFER_TOO_SMALL 2
#define MINAGENT_RET_UNKNOWN_TOOL 3
#define MINAGENT_RET_INTERNAL 4

#define MINAGENT_FIRST_BUFFER_BYTES (64u * 1024u)
#define MINAGENT_MAX_RESULT_BYTES (8u * 1024u * 1024u)
#define MINAGENT_MAX_UI_JSON_BYTES (128u * 1024u)

/* Callbacks are valid until minagent_plugin_shutdown returns and may be
 * invoked from any thread owned by the plugin. */
typedef struct MinagentHostApi {
  uint32_t abi_version; /* must be MINAGENT_PLUGIN_ABI */
  void *user_data;
  void (*log)(void *user_data, int level, const char *message_utf8);
  void (*ui)(void *user_data, const char *event_json_utf8);
  int (*is_cancelled)(void *user_data);
} MinagentHostApi;

/* Required exports. */
uint32_t minagent_plugin_abi_version(void);
int32_t minagent_plugin_init(const MinagentHostApi *host, const char *info_json);
int32_t minagent_plugin_invoke(const char *tool, const char *args_json, char *out,
                               size_t out_cap, size_t *out_len);
int32_t minagent_plugin_shutdown(void);

#ifdef __cplusplus
}
#endif

#endif /* MINAGENT_PLUGIN_H */

