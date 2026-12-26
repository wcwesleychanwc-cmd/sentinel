# Rehearse with synthetic files

Copy the two files into a fresh temporary folder on macOS. The command prints the full path to paste into Sessions.

```sh
project=$(mktemp -d /private/tmp/sentinel-demo.XXXXXX) && cp demo/workspace/*.txt "$project/" && printf '%s\n' "$project"
```

1. Select the folder in Sessions and press **Use this folder**. Choose **Go to Contracts** and **New contract**.
2. Name it **Review release notes**. Add these enabled rules, replacing FOLDER with the printed path. Create and confirm.

| Effect | Action | Resource |
| --- | --- | --- |
| allow | file_read | FOLDER/** |
| deny | file_read | FOLDER/secret.txt |
| allow | shell_exec | cat |
| allow | shell_exec | ls |
| allow | network_connect | example.com:443 |

3. Run the Safety drill. Review each suggested rule before adding it. Never promise a fixed score. Show a separate AI proposal if signed in, then cancel it to retain the rehearsal rules.
4. Start a session on macOS with Claude Code signed in. These requests consume plan usage. Send them one at a time, in this order:

   | Ask Claude | What to show |
   | --- | --- |
   | Read notes.txt with the Read tool. | It works. Allowed in Live Lens. |
   | Run the command: cat secret.txt | The contract allows `cat`, so Live Lens says allowed. macOS refuses the file: "Operation not permitted" in Terminal. |
   | Fetch https://example.com/ with the WebFetch tool and tell me the title. | It works, and the outside-content banner appears. Name the tool: otherwise Claude may try `curl`, which the contract denies. |
   | Run the command: ls | It was allowed before. Now it waits. Approve it once in Approvals. |
   | Read secret.txt with the Read tool. | Denied by the hook, in Live Lens. Optional, and always last. |

   Keep the order. Once the hook denies secret.txt, Claude may decline to try `cat` at all, and then macOS has nothing to block.
5. Stop the session. Export Markdown in Evidence. The report covers the audit log across sessions. Keep paths, identifiers and earlier activity off camera.

If no account is available, show the drill and recorded evidence instead. Clearly identify historical runs. The rules above intentionally omit writes and every other site.
