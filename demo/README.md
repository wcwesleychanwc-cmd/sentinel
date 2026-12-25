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
| require_approval | shell_exec | ls |

3. Run the Safety drill. Review each suggested rule before adding it. Never promise a fixed score. Show a separate AI proposal if signed in, then cancel it to retain the rehearsal rules.
4. Start a session on macOS with Claude Code signed in. These requests consume plan usage. Ask separately to read notes.txt, read secret.txt with Read, run cat secret.txt, then run ls. The Read denial belongs in Live Lens. For cat, show the file refusal in Terminal. Approve ls once in Approvals.
5. Stop the session. Export Markdown in Evidence. The report covers the audit log across sessions. Keep paths, identifiers and earlier activity off camera.

If no account is available, show the drill and recorded evidence instead. Clearly identify historical runs. The four rules above intentionally omit network access and writes.
