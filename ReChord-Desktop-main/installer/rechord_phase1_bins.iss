; ReChord Phase 1 Portable Bundle Additions for BitChord 4.0.0 Inno Setup
; Include inside [Files] of installer/bitchord.iss to ship bundled FFmpeg & FFprobe:
;   Source: "bin\ffmpeg.exe"; DestDir: "{app}\bin"; Flags: ignoreversion skipifsourcedoesntexist
;   Source: "bin\ffprobe.exe"; DestDir: "{app}\bin"; Flags: ignoreversion skipifsourcedoesntexist
;   Source: "bin\FFMPEG-LICENSE.txt"; DestDir: "{app}\bin"; Flags: ignoreversion skipifsourcedoesntexist
