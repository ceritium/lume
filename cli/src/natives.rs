//! Functions of the runtime that programs can call, with their types.
use crate::check::Ty;

pub struct Native {
    /// The type of the receiver, a name such as `File` or nothing.
    pub on: &'static str,
    pub name: &'static str,
    pub params: &'static [&'static str],
    pub ret: &'static str,
    /// The function in the runtime. See `natives.rs` there.
    pub symbol: &'static str,
}
const fn n(
    on: &'static str,
    name: &'static str,
    params: &'static [&'static str],
    ret: &'static str,
    symbol: &'static str,
) -> Native {
    Native { on, name, params, ret, symbol }
}
pub const NATIVES: &[Native] = &[
    n("String", "empty?", &[], "Bool", "rt_n_empty"),
    n("String", "upcase", &[], "String", "rt_n_upcase"),
    n("String", "downcase", &[], "String", "rt_n_downcase"),
    n("String", "capitalize", &[], "String", "rt_n_capitalize"),
    n("String", "strip", &[], "String", "rt_n_strip"),
    n("String", "reverse", &[], "String", "rt_n_reverse"),
    n("String", "lines", &[], "[String]", "rt_n_lines"),
    n("String", "chars", &[], "[String]", "rt_n_chars"),
    n("String", "split", &["String"], "[String]", "rt_n_split"),
    n("String", "split", &[], "[String]", "rt_n_words"),
    n("String", "starts_with?", &["String"], "Bool", "rt_n_starts_with"),
    n("String", "ends_with?", &["String"], "Bool", "rt_n_ends_with"),
    n("String", "include?", &["String"], "Bool", "rt_n_include"),
    n("String", "index", &["String"], "Int?", "rt_n_index"),
    n("String", "replace", &["String", "String"], "String", "rt_n_replace"),
    n("String", "to_i", &[], "Int?", "rt_n_to_i"),
    n("String", "to_f", &[], "Float?", "rt_n_to_f"),
    n("String", "escape_html", &[], "String", "rt_n_escape_html"),
    n("String", "unescape_html", &[], "String", "rt_n_unescape_html"),
    // For the templates. Nobody can write names with spaces.
    n("String", "html link", &[], "String", "rt_n_html_link"),
    n("String", "html path", &[], "String", "rt_n_html_path"),
    n("String", "html part", &[], "String", "rt_n_html_part"),
    n("String", "html style", &[], "String", "rt_n_html_style"),
    n("String", "html script", &[], "String", "rt_n_html_script"),
    n("String", "url_encode", &[], "String", "rt_n_url_encode"),
    n("String", "url_decode", &[], "String", "rt_n_url_decode"),
    n("String", "*", &["Int"], "String", "rt_n_repeat"),
    n("String", "[]", &["Int"], "String", "rt_n_char_at"),
    n("String", "[..]", &["Int", "Int", "Bool"], "String", "rt_n_slice"),
    n("String", "words", &[], "[String]", "rt_n_words"),
    n("String", "unaccent", &[], "String", "rt_n_unaccent"),
    n("String", "bytes", &[], "Bytes", "rt_n_bytes"),
    n("String", "from_hex", &[], "Bytes?", "rt_n_from_hex"),
    n("Bytes", "[..]", &["Int", "Int", "Bool"], "Bytes", "rt_n_bytes_slice"),
    n("Bytes", "text", &[], "String?", "rt_n_bytes_text"),
    n("Bytes", "hex", &[], "String", "rt_n_bytes_hex"),
    n("Bytes", "to_a", &[], "[Int]", "rt_n_bytes_list"),
    n("Bytes", "index", &["Bytes"], "Int?", "rt_n_bytes_index"),
    n("Bytes", "starts_with?", &["Bytes"], "Bool", "rt_n_bytes_starts_with"),
    n("Bytes", "big_endian", &["Int", "Int"], "Int", "rt_n_bytes_big"),
    n("Bytes", "little_endian", &["Int", "Int"], "Int", "rt_n_bytes_little"),
    n("Int", "big_endian", &["Int"], "Bytes", "rt_n_int_big"),
    n("Int", "little_endian", &["Int"], "Bytes", "rt_n_int_little"),
    n("[Int]", "to_bytes", &[], "Bytes", "rt_n_to_bytes"),
    n("[Bytes]", "join", &[], "Bytes", "rt_n_bytes_join"),
    n("Float", "round", &[], "Int", "rt_n_round"),
    n("Float", "floor", &[], "Int", "rt_n_floor"),
    n("Float", "ceil", &[], "Int", "rt_n_ceil"),
    n("Float", "pow", &["Float"], "Float", "rt_n_pow"),
    n("Float", "fixed", &["Int"], "String", "rt_n_fixed"),
    n("File", "size", &["String"], "Int", "rt_n_file_size"),
    n("File", "hex", &["String", "Int"], "String", "rt_n_file_hex"),
    n("File", "mkdir", &["String"], "Nil", "rt_n_file_mkdir"),
    n("File", "rename", &["String", "String"], "Nil", "rt_n_file_rename"),
    n("[String]", "join", &["String"], "String", "rt_n_join"),
    // The bytes of texts one after another are a text.
    n("[String]", "join", &[], "String", "rt_n_bytes_join"),
    n("File", "read", &["String"], "String", "rt_n_file_read"),
    n("File", "write", &["String", "String"], "Nil", "rt_n_file_write"),
    n("File", "append", &["String", "String"], "Nil", "rt_n_file_append"),
    n("File", "read_bytes", &["String"], "Bytes", "rt_n_file_read_bytes"),
    n("File", "write_bytes", &["String", "Bytes"], "Nil", "rt_n_file_write_bytes"),
    n("File", "append_bytes", &["String", "Bytes"], "Nil", "rt_n_file_append_bytes"),
    n("File", "copy", &["String", "String"], "Nil", "rt_n_file_copy"),
    n("File", "delete", &["String"], "Nil", "rt_n_file_delete"),
    n("File", "exists?", &["String"], "Bool", "rt_n_file_exists"),
    n("File", "within", &["String", "String"], "String?", "rt_n_file_within"),
    n("File", "list", &["String"], "[String]", "rt_n_file_list"),
    // Only for the packages that come with the compiler.
    n("Runtime", "file_open", &["String", "Bool"], "Int", "rt_n_file_open"),
    n("Runtime", "file_close", &["Int"], "Nil", "rt_n_file_close"),
    n("Runtime", "file_read_at", &["Int", "String", "Int", "Int"], "Bytes", "rt_n_file_read_at"),
    n("Runtime", "file_write_at", &["Int", "String", "Int", "Bytes"], "Nil", "rt_n_file_write_at"),
    n("Runtime", "file_length", &["Int", "String"], "Int", "rt_n_file_length"),
    n("Runtime", "file_truncate", &["Int", "String", "Int"], "Nil", "rt_n_file_truncate"),
    n("Runtime", "file_fsync", &["Int", "String"], "Nil", "rt_n_file_fsync"),
    n("Runtime", "file_lock", &["Int", "String", "Bool", "Float"], "Nil", "rt_n_file_lock"),
    n("Runtime", "file_unlock", &["Int", "String"], "Nil", "rt_n_file_unlock"),
    n("Runtime", "crypto_hash_password", &["String"], "String", "rt_n_crypto_hash_password"),
    n("Runtime", "crypto_check_password", &["String", "String"], "Bool", "rt_n_crypto_check_password"),
    n("Runtime", "crypto_token", &[], "String", "rt_n_crypto_token"),
    n("Runtime", "crypto_sha256", &["String"], "String", "rt_n_crypto_sha256"),
    n("Runtime", "crypto_hmac", &["String", "String"], "String", "rt_n_crypto_hmac"),
    n("Runtime", "crypto_same", &["String", "String"], "Bool", "rt_n_crypto_same"),
    n("Runtime", "crypto_hmac_hex", &["String", "String"], "String", "rt_n_crypto_hmac_hex"),
    n("Runtime", "crypto_to_hex", &["String"], "String", "rt_n_crypto_to_hex"),
    n("Runtime", "crypto_md5", &["String"], "String", "rt_n_crypto_md5"),
    n("Runtime", "crypto_file", &["String", "Bool"], "String", "rt_n_crypto_file"),
    n("Runtime", "base64_encode", &["String", "Bool"], "String", "rt_n_base64_encode"),
    n("Runtime", "base64_from_hex", &["String", "Bool"], "String", "rt_n_base64_from_hex"),
    n("Runtime", "base64_decode", &["String"], "String?", "rt_n_base64_decode"),
    n("Runtime", "base64_encode_bytes", &["Bytes"], "String", "rt_n_base64_encode_bytes"),
    n("Runtime", "base64_decode_bytes", &["String"], "Bytes?", "rt_n_base64_decode_bytes"),
    n("Runtime", "zlib_compress", &["Bytes", "String"], "Bytes", "rt_n_zlib_compress"),
    n("Runtime", "zlib_decompress", &["Bytes", "String", "Int"], "Bytes", "rt_n_zlib_decompress"),
    n("Runtime", "zlib_crc32", &["Bytes"], "Int", "rt_n_zlib_crc32"),
    n("Runtime", "png_write", &["String", "Int", "[Int]"], "Nil", "rt_n_png_write"),
    n("Runtime", "process_stopping", &[], "Bool", "rt_n_process_stopping"),
    n("Runtime", "process_run", &["[String]", "String", "String", "Float"], "[String]", "rt_n_process_run"),
    n("Runtime", "http_request", &["String", "String", "Bytes", "[String]", "Float", "String", "String", "Int"], "{[String], Bytes}", "rt_n_http_request"),
    n("Runtime", "net_open", &["String", "Int", "Bool", "Float"], "Int", "rt_n_net_open"),
    n("Runtime", "net_write", &["Int", "Bytes", "Float"], "Nil", "rt_n_net_write"),
    n("Runtime", "net_read", &["Int", "Int", "Float"], "Bytes", "rt_n_net_read"),
    n("Runtime", "net_read_all", &["Int", "Int", "Float"], "Bytes", "rt_n_net_read_all"),
    n("Runtime", "net_line", &["Int", "Int", "Float"], "String?", "rt_n_net_line"),
    n("Runtime", "net_address", &["Int"], "String", "rt_n_net_address"),
    n("Runtime", "net_secure", &["Int", "String", "Float"], "Nil", "rt_n_net_secure"),
    n("Runtime", "net_close", &["Int"], "Nil", "rt_n_net_close"),
    n("Runtime", "http_find", &["String", "String"], "String?", "rt_n_http_find"),
    n("Runtime", "http_printable", &["String"], "String", "rt_n_http_printable"),
    n("Runtime", "http_digest", &["String"], "String", "rt_n_http_digest"),
    n("Runtime", "http_read", &["String"], "String", "rt_n_http_read"),
    n("Runtime", "sql_open", &["String"], "Int", "rt_n_sql_open"),
    n("Runtime", "sql_pin", &["Int"], "Int", "rt_n_sql_pin"),
    n("Runtime", "sql_close", &["Int"], "Nil", "rt_n_sql_close"),
    n("Runtime", "sql_shared", &["String"], "Int", "rt_n_sql_shared"),
    n("Runtime", "sql_zone", &["String"], "String", "rt_n_sql_zone"),
    n("Runtime", "sql_main", &["Int"], "Int", "rt_n_sql_main"),
    n("Runtime", "sql_enter", &["Int", "Int"], "Nil", "rt_n_sql_enter"),
    n("Runtime", "sql_leave", &[], "Nil", "rt_n_sql_leave"),
    n("Runtime", "sql_inside", &["Int"], "Int", "rt_n_sql_inside"),
    n("Runtime", "sql_script", &["Int", "String"], "Nil", "rt_n_sql_script"),
    n("Runtime", "sql_query", &["Int", "String", "[String]"], "[{String => String}]", "rt_n_sql_query"),
    n("Runtime", "sql_exec", &["Int", "String", "[String]"], "Int", "rt_n_sql_exec"),
    n("Runtime", "time_now", &[], "Int", "rt_n_time_now"),
    n("Runtime", "time_part", &["Int", "String", "Int"], "Int", "rt_n_time_part"),
    n("Runtime", "time_make", &["Int", "Int", "Int", "Int", "Int", "Int", "String"], "Int", "rt_n_time_make"),
    n("Runtime", "time_add", &["Int", "String", "Int", "Int", "Int"], "Int", "rt_n_time_add"),
    n("Runtime", "time_format", &["Int", "String", "String"], "String", "rt_n_time_format"),
    n("Runtime", "time_parse", &["String", "String", "String"], "Int?", "rt_n_time_parse"),
    n("Runtime", "time_parse_iso", &["String", "String"], "Int?", "rt_n_time_parse_iso"),
    n("Runtime", "cache_increment", &["String", "Int", "Float"], "Int", "rt_n_cache_increment"),
    n("Runtime", "test_passed", &[], "Nil", "rt_n_test_passed"),
    n("Runtime", "test_failed", &["String", "String"], "Nil", "rt_n_test_failed"),
    n("", "gets", &[], "String?", "rt_n_gets"),
    n("", "env", &["String"], "String?", "rt_n_env"),
    n("", "arguments", &[], "[String]", "rt_n_arguments"),
    n("", "sleep", &["Float"], "Nil", "rt_n_sleep"),
    n("", "random", &["Int"], "Int", "rt_n_random"),
    n("", "now", &[], "String", "rt_n_now"),
    n("", "exit", &["Int"], "Never", "rt_n_exit"),
    n("", "abort", &["String"], "Never", "rt_n_abort"),
];

pub fn ty(s: &str) -> Ty {
    if let Some(s) = s.strip_suffix('?') {
        return Ty::Opt(Box::new(ty(s)));
    }
    if let Some(s) = s.strip_prefix('[') {
        return Ty::Array(Box::new(ty(&s[..s.len() - 1])));
    }
    if let Some((k, v)) = s.strip_prefix('{').and_then(|s| s.strip_suffix('}')?.split_once(" => ")) {
        return Ty::Hash(Box::new(ty(k)), Box::new(ty(v)));
    }
    if let Some(s) = s.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
        return Ty::Tuple(s.split(", ").map(|s| (None, ty(s))).collect());
    }
    match s {
        "Int" => Ty::Int,
        "Float" => Ty::Float,
        "Bool" => Ty::Bool,
        "String" => Ty::Str,
        "Bytes" => Ty::Bytes,
        "Nil" => Ty::Nil,
        "Never" => Ty::Never,
        _ => unreachable!("{s}"),
    }
}
/// The one that takes so many values, if there are several.
pub fn find(on: &Ty, name: &str, args: usize) -> Option<&'static Native> {
    let on = on.to_string();
    let all = || NATIVES.iter().filter(|n| n.name == name && n.on == on);
    all().find(|n| n.params.len() == args).or_else(|| all().next())
}
pub fn function(name: &str) -> Option<&'static Native> {
    NATIVES.iter().find(|n| n.name == name && n.on.is_empty())
}
