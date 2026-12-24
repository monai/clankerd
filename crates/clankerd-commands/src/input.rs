use crate::parse;
use libclankerd::{Mount, SocketBinding};
use serde::{Deserialize, Deserializer, de::Error};
use std::path::PathBuf;

pub(crate) fn from_str<'de, D, T>(input: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    String::deserialize(input)?
        .parse()
        .map_err(D::Error::custom)
}

pub(crate) fn from_str_option<'de, D, T>(input: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    from_str(input).map(Some)
}

pub(crate) fn size_option<'de, D: Deserializer<'de>>(input: D) -> Result<Option<u64>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Size {
        Bytes(u64),
        Text(String),
    }
    match Size::deserialize(input)? {
        Size::Bytes(bytes) => Ok(Some(bytes)),
        Size::Text(text) => parse::size(&text).map(Some).map_err(D::Error::custom),
    }
}

fn parse_list<'de, D, T>(
    input: D,
    parse: impl Fn(&str) -> Result<T, String>,
) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
{
    Vec::<String>::deserialize(input)?
        .iter()
        .map(|value| parse(value).map_err(D::Error::custom))
        .collect()
}

pub(crate) fn mounts<'de, D: Deserializer<'de>>(input: D) -> Result<Vec<Mount>, D::Error> {
    parse_list(input, parse::typed_mount)
}

pub(crate) fn volume_mounts(input: serde_json::Value) -> Result<Vec<Mount>, serde_json::Error> {
    parse_list(input, parse::parse_mount)
}

pub(crate) fn sockets<'de, D: Deserializer<'de>>(input: D) -> Result<Vec<SocketBinding>, D::Error> {
    parse_list(input, parse::socket)
}

pub(crate) fn guest_mount_targets<'de, D: Deserializer<'de>>(
    input: D,
) -> Result<Vec<PathBuf>, D::Error> {
    parse_list(input, parse::guest_mount_target)
}

pub(crate) fn guest_socket_paths<'de, D: Deserializer<'de>>(
    input: D,
) -> Result<Vec<PathBuf>, D::Error> {
    parse_list(input, parse::guest_socket_path)
}

pub(crate) fn subnets<'de, D: Deserializer<'de>>(
    input: D,
) -> Result<Vec<libclankerd::Subnet>, D::Error> {
    parse_list(input, |text| text.parse())
}
