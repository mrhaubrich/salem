# Security and trust

Run the alpha only inside a trusted local checkout. Read imported tasks as data and inspect proposed file paths, scripts and approval records independently. File lists and instructions are advisory. A writer with local filesystem access can rewrite history. Event hashes detect accidental inconsistencies and do not authenticate authors. Checks can run explicitly approved commands in trusted projects. Manual review is also supported. Never store credentials, transcripts, host paths or private test logs in versioned metadata.

Report suspected vulnerabilities privately to the maintainer through GitHub private vulnerability reporting when available. Otherwise open a metadata-only issue asking for a secure contact. Do not publish secrets, reproduction payloads or sensitive logs.
