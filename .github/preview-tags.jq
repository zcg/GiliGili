[
  .[]
  | select(.prerelease and (.draft | not))
  | .tag_name as $tag
  | ($tag | capture("^v[0-9]+[.][0-9]+[.][0-9]+-preview[.](?<run>[1-9][0-9]*)$").run | tonumber) as $run
  | .assets[]
  | select(.state == "uploaded")
  | .name | capture("^giligili-build-(?<platform>desktop|android|ios|tvos)[.]json$")
  | {key: .platform, value: $tag, run: $run}
]
| sort_by(.run) | from_entries
