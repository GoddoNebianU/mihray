pub const HELP: &str = "\
mihray-cli 0.1.0 - agent-facing CLI for the mihray DAW

USAGE
  mihray-cli [GLOBAL OPTIONS] <COMMAND> [OPTIONS]

GLOBAL OPTIONS
  -p, --project <PATH>   Project file, or a directory containing project.json.
                         Default: $MIHRAY_PROJECT, otherwise ./project.json
  -h, --help             Show this help and exit 0
  -V, --version          Show the version and exit 0

MODEL
  A project holds channels (instruments), patterns (named MIDI files), tracks
  (timeline lanes) and clips (a pattern placed on a lane). Notes belong to
  patterns and carry a MIDI channel. Clip start/length/offset are in beats.

COMMANDS
  info
      Print the project summary. Read-only and lock-free. A missing project
      returns ok with \"exists\": false. Includes channels, patterns, tracks,
      clips, duration, and orphan_notes (notes whose channel is missing).

  schema
      Print a machine-readable JSON description of the grammar, notes schema,
      selectors, commands, exit codes and environment variables.

  channel add [--name NAME] [--midi-channel N] [--program N] [--volume F]
              [--pan F] [--muted BOOL] [--solo BOOL] [--articulation NAME]
      Append a channel. Default name is the smallest unique \"Channel N\";
      midi-channel defaults to the smallest free slot (0..=15); program 0,
      volume 0.8, pan 0.0, muted/solo false, articulation sustain.
      Channel 9 (GM drums) only accepts program 0..=8. Maximum 16 channels.

  channel set --channel <SEL> [--name NAME] [--midi-channel N] [--program N]
              [--volume F] [--pan F] [--muted BOOL] [--solo BOOL]
              [--articulation NAME]
      Update channel fields (at least one). Changing --midi-channel requires a
      free channel and rewrites every note on the old channel to the new one,
      reporting \"rewritten_notes\".

  channel delete --channel <SEL>
      Remove channel metadata only. Notes whose channel is orphaned stay on
      disk and are reported by info.orphan_notes. No file is deleted.

  pattern add [--name NAME] [--file PATH]
      Append a pattern. Default name is the smallest unique \"Pattern N\";
      without --file a unique midi/patternNN.mid is created (empty MIDI at the
      project bpm, ppq 480). --file creates the file only if missing; existing
      files are never overwritten. A file must not be referenced elsewhere.

  pattern set --pattern <SEL> [--name NAME] [--file PATH]
      Update pattern metadata only (at least one). Does not create or move the
      MIDI file. Names are unique; file paths must not be referenced by another
      pattern.

  pattern delete --pattern <SEL>
      Remove pattern metadata and every clip referencing it (reports
      \"removed_clips\"). The .mid file is left on disk.

  track add [--name NAME] [--muted BOOL] [--solo BOOL] [--linked-channel <SEL>]
      Append a timeline lane. Default name is the smallest unique \"Track N\".
      --linked-channel must reference an existing channel.

  track set --track <SEL> [--name NAME] [--muted BOOL] [--solo BOOL]
            [--linked-channel <SEL>|none]
      Update lane fields (at least one); \"none\" clears the linked channel.

  track delete --track <SEL>
      Remove the lane and its clips; pattern files are untouched.

  clip add --track <SEL> --pattern <SEL> [--start BEATS] [--length BEATS|auto]
           [--offset BEATS] [--muted BOOL]
      Append a clip. start/offset default 0 and must be >= 0; length \"auto\"
      (or omitted) plays to the pattern end; a numeric length must be > 0.
      Clip overlap on a lane is allowed.

  clip set --track <SEL> --clip <INDEX> [--pattern <SEL>] [--start BEATS]
           [--length BEATS|auto] [--offset BEATS] [--muted BOOL]
      Update clip fields (at least one). --clip is a 0-based index within the
      track.

  clip delete --track <SEL> --clip <INDEX>
      Remove a clip by index.

  notes get --pattern <SEL> [--channel <SEL>]
      Print notes (beats, with channel) for a pattern, optionally only one
      channel. Missing pattern file is NOT_FOUND. Reports project \"bpm\", the
      file's own \"file_bpm\", and \"ppq\".

  notes set --pattern <SEL> [--channel <SEL>]
            (--notes <JSON> | --notes-file <PATH|->) [--ppq N]
      Replace notes. With --channel only that channel's notes are replaced;
      without it every note must carry a channel and the whole pattern is
      replaced. Creates a missing file with ppq 480. Writes the project bpm;
      use \"project set --bpm\" to change tempo.

  notes add --pattern <SEL> [--channel <SEL>]
            (--notes <JSON> | --notes-file <PATH|->) [--ppq N]
      Append notes, then sort by (start, channel, key, length). Same channel
      rules as notes set.

  notes transpose --pattern <SEL> [--channel <SEL>] --semitones <I32>
      Shift keys by semitones, clamping to 0..=127 and reporting \"clamped\".
      Scoped to one channel when --channel is given.

  notes clear --pattern <SEL> [--channel <SEL>]
      Clear one channel's notes, or every note when --channel is absent.

  project set [--loop BOOL] [--soundfont PATH] [--bpm F] [--key NAME]
      Update project settings (at least one). --bpm must be in 20..=400;
      --key must be one of the supported key signatures.

  export --output <PATH> [--format wav|mp3] [--start S] [--end S]
         [--sample-rate HZ]
      Render the whole timeline to WAV (native) or MP3 (via ffmpeg).
      --format defaults to the output extension, otherwise WAV. A conflicting
      explicit --format is VALIDATION. --start defaults to 0, --end to the
      timeline end, --sample-rate to 44100. Missing project is NOT_FOUND.

  score check --input <PATH> [--lenient]
      Parse a ScoreScript v2 file and print its summary. Parse errors are
      VALIDATION (details.errors); read errors are IO. --lenient suppresses
      overlap errors.

  score apply --pattern <SEL> --channel <SEL> --input <PATH>
              [--part NAME] [--lenient]
      Replace only the target channel's notes in the pattern with one
      ScoreScript part's sounding notes, stamped with that channel. Other
      channels are preserved. Without --part a single-part score is used
      automatically; a multi-part score without --part is VALIDATION listing
      the parts, and an unknown --part is NOT_FOUND. Project %tempo/%cc/
      %pitchbend/mix are ignored.

  score render --input <PATH> --output <PATH> [--lenient] [--velocity N]
      Write a type-1 MIDI file from the score. --velocity is 0..=127
      (default 96). Parse errors are VALIDATION; write errors are IO.

SELECTORS
  <SEL> is one of:
    <decimal>  0-based index, e.g. 0 or 12
    @name      exact name, e.g. @Drums (use this for numeric names)
    name       exact name for a bare non-numeric token, e.g. Drums
  Clip selection (--clip) is always a 0-based index within its track.
  Index out of range or no match is NOT_FOUND with details.available.
  A name matching more than one item is CONFLICT with details.matches.

NOTES JSON
  A JSON array of note objects, or an object {\"notes\": [...]}:
    {\"key\": 60, \"velocity\": 100, \"start\": 0.0, \"length\": 1.0, \"channel\": 0}
  key       integer 0..=127
  velocity  integer 1..=127
  start     finite number >= 0 (beats)
  length    finite number > 0 (beats)
  channel   optional integer 0..=15; defaults to --channel when given
  Unknown fields and trailing garbage are rejected. Validation errors include
  the offending index and field. --notes-file - reads stdin.

OUTPUT
  Success: one JSON object on stdout with \"ok\": true and \"command\".
  Mutations include \"changed\": true/false.
  Failure: stdout empty, one JSON object on stderr:
    {\"ok\":false,\"error\":{\"code\":\"...\",\"message\":\"...\",\"details\":{}}}

EXIT CODES
  0  success
  1  INTERNAL
  2  USAGE
  3  NOT_FOUND
  4  VALIDATION
  5  IO, LOCK_BUSY
  6  CONFLICT

ENVIRONMENT
  MIHRAY_PROJECT          Default project path when -p/--project is absent.
  MIHRAY_LOCK_TIMEOUT_MS  Lock wait in milliseconds (default 5000).

EXAMPLE
  mihray-cli -p ./demo channel add --name Drums --program 0 --articulation staccato
  mihray-cli -p ./demo pattern add --name Beat
  mihray-cli -p ./demo track add --name Lane --linked-channel @Drums
  mihray-cli -p ./demo clip add --track Lane --pattern Beat --start 0
  mihray-cli -p ./demo notes set --pattern Beat --channel @Drums \\
    --notes '[{\"key\":36,\"velocity\":110,\"start\":0,\"length\":0.5}]'
";
