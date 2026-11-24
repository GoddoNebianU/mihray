pub const HELP: &str = "\
mihray-cli 0.1.0 - agent-facing CLI for the mihray DAW

USAGE
  mihray-cli [GLOBAL OPTIONS] <COMMAND> [OPTIONS]

GLOBAL OPTIONS
  -p, --project <PATH>   Project file, or a directory containing project.json.
                         Default: $MIHRAY_PROJECT, otherwise ./project.json
  -h, --help             Show this help and exit 0
  -V, --version          Show the version and exit 0

COMMANDS
  info
      Print the project summary. Read-only and lock-free. Missing project
      returns ok with \"exists\": false. Scene errors are reported per scene.

  schema
      Print a machine-readable JSON description of the notes schema,
      selectors, commands, exit codes and environment variables.

  notes get --track <SEL> --scene <SEL>
      Print notes (beats) for a scene. Missing scene file is NOT_FOUND.

  notes set --track <SEL> --scene <SEL>
            (--notes <JSON> | --notes-file <PATH|->) [--bpm F] [--ppq N]
      Replace all notes. Empty array clears. Creates a missing scene file
      with defaults bpm 120 / ppq 480, preserving existing tempo otherwise.

  notes add --track <SEL> --scene <SEL>
            (--notes <JSON> | --notes-file <PATH|->) [--bpm F] [--ppq N]
      Append notes, then sort by (start, key, length).

  notes transpose --track <SEL> --scene <SEL> --semitones <I32>
      Shift keys by semitones, clamping to 0..=127 and reporting \"clamped\".

  notes clear --track <SEL> --scene <SEL>
      Write an empty scene file.

  scene add --track <SEL> [--name NAME] [--file PATH] [--start SECONDS]
      Append a scene. Default name is the smallest unique \"Scene N\";
      default file is a unique midi/trackNN_sceneNN.mid. Creates an empty
      MIDI when the file is missing; never overwrites existing content.

  scene set --track <SEL> --scene <SEL>
            [--name NAME] [--file PATH] [--start SECONDS]
      Update scene metadata (at least one flag). Does not move or create
      the MIDI file. Names must be unique within the track; file paths must
      not be referenced by another scene.

  track add [--name NAME] [--program N] [--volume F] [--muted BOOL]
      Append a track (maximum 16). Default name is the smallest unique
      \"Track N\"; program 0, volume 0.8, muted false. Track index 9 (GM
      channel 10 / drums) only accepts program 0..=8.

  track set --track <SEL>
            [--name NAME] [--program N] [--volume F] [--muted BOOL]
      Update track fields (at least one flag). Names must be unique.

  project set [--loop BOOL] [--soundfont PATH]
      Update project settings (at least one flag).

  export --output <PATH> [--format wav|mp3] [--start S] [--end S]
         [--sample-rate HZ]
      Render the whole timeline to WAV (native) or MP3 (via ffmpeg).
      --format defaults to the output extension, otherwise WAV. A given
      --format that conflicts with a .wav/.mp3 output is VALIDATION; other
      or missing extensions are replaced with the chosen format's.
      --start defaults to 0, --end to the timeline end, --sample-rate to
      44100. Missing project is NOT_FOUND; render/write/ffmpeg errors are IO.

SELECTORS
  <SEL> is one of:
    <decimal>  0-based index, e.g. 0 or 12
    @name      exact name, e.g. @Drums (use this for numeric names)
    name       exact name for a bare non-numeric token, e.g. Drums
  Index out of range or no match is NOT_FOUND. A name matching more than
  one track/scene is CONFLICT, with the matching indices in details.

NOTES JSON
  A JSON array of note objects, or an object {\"notes\": [...]}:
    {\"key\": 60, \"velocity\": 100, \"start\": 0.0, \"length\": 1.0}
  key       integer 0..=127
  velocity  integer 1..=127
  start     finite number >= 0 (beats)
  length    finite number > 0 (beats)
  Unknown fields and trailing garbage are rejected. Validation errors
  include the offending index and field. --notes-file - reads stdin.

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
  mihray-cli -p ./demo notes set --track @Drums --scene 0 \\
    --notes '[{\"key\":36,\"velocity\":110,\"start\":0,\"length\":0.5}]'
";
