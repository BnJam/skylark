require 'json'

# Parse raw JSON data and return a Ruby hash.
def parse_data(raw)
  JSON.parse(raw, symbolize_names: true)
rescue JSON::ParserError => e
  { error: e.message }
end

# Format a hash as a pretty-printed JSON string.
def format_output(data)
  JSON.pretty_generate(data)
end
