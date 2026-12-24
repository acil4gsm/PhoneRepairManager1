# Automatic backup operations

## Activation and schedule

The scheduler is started with the desktop application and remains idle until the automatic recovery master key is available in the current Windows account's Credential Manager. It checks the local Windows clock every 30 seconds and creates at most one internal archive per scheduled local calendar day, beginning at 02:00.

If the application was closed during a scheduled backup, the next launch creates one catch-up archive for the most recently missed day before creating the current day's archive. It deliberately does not generate a burst of archives for every missed day. The daily filename is stable: `auto-YYYYMMDD.prmbak`.

## Destinations and retry

The primary destination is the application data directory under `Backups/Automatic`. It is always created first and the archive is verified before publication.

An optional external directory is configured in Settings. It must already exist, be writable, and be outside the application data directory. The scheduler mirrors verified internal archives to that directory. A missing/unavailable drive, share, or copy error does not remove the internal archive; the mirror is retried on later scheduler checks. Copies are written to a temporary file, flushed, SHA-256 compared with the source, and atomically renamed into place. Existing files are never overwritten; a conflicting file is left untouched and reported in the application log.

The external directory is optional. Without one, the verified internal daily backup still runs.

## Retention

Retention is evaluated independently for the internal and external destinations when new archives arrive:

- Keep the newest 30 daily archives.
- Keep the newest archive from each of the next 8 older calendar weeks.
- Keep the newest archive from each of the next 12 older calendar months.

Archives are validated with the locally protected automatic recovery key before they can be considered for pruning. Invalid or unverified files are retained for inspection and are not treated as safe restore points. Pruning is skipped unless more than 50 archives validate, and the selected plan always retains restore points.

## Recovery and operational limits

The one-time recovery code is not stored by the application. The derived master key is protected by the current Windows account's Credential Manager. To recover on another computer, the user must supply the recovery code saved outside the original computer.

The scheduler runs only while the application process is running. Windows startup/login task registration is not part of this implementation. If the application remains closed, the single catch-up occurs on the next launch.
