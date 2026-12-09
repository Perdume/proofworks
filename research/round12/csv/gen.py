import json
# RFC 4180 edge cases. Each is raw CSV text; we compare parsed rows (list of lists).
CASES = [
  'a,b,c\n1,2,3\n',
  'a,"b,c",d\n',                       # quoted comma
  '"a""b",c\n',                        # escaped quote ""
  'a,"line1\nline2",c\n',              # embedded newline in quoted field
  'a,"line1\r\nline2",c\n',            # embedded CRLF
  'a,b\r\nc,d\r\n',                    # CRLF row sep
  'a,b,\n',                            # trailing empty field
  'a,,c\n',                            # empty middle field
  '"a",b\n',                           # leading quoted
  'a,b\n\n c,d\n',                     # blank line in middle
  '"unterminated,a\n',                 # unterminated quote
  'a,"b"c,d\n',                        # text after closing quote
  'a, "b",c\n',                        # space before quote (quote not special?)
  'a,"b" ,c\n',                        # space after closing quote
  'col1,col2\nx\n',                    # ragged: fewer fields
  'col1,col2\nx,y,z\n',                # ragged: more fields
  'a\tb,c\n',                          # tab in field
  '\xEF\xBB\xBFa,b\n',                 # UTF-8 BOM
  'a,b\n',                             # simple
  '"","x"\n',                          # empty quoted field
  'a,"b\n\nc",d\n',                    # multiple embedded newlines
  '"a,b"\n',                           # single quoted with comma
  'a,b,c',                             # no trailing newline
  '"12,34",56\n',                      # quoted number-with-comma
]
json.dump(CASES, open('docs.json','w'))
print(len(CASES),'csv docs')
