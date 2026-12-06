// SPDX-License-Identifier: MPL-2.0

//! The Care-era package manifests (as the BB5 corpus spells them): a VariantPackingList
//! (`.vpl`: tracking, the variant's identity, its files with type, subtype, flags and CRC-32), a signature file
//! (`*_signature.bin`: one hex `DigitalSignature` per signed file), a DCP's product configuration
//! (`ProductConfiguration/<TYPE>.xml`: the flash use cases with their `<Init>` platform) and variant configuration
//! (`VariantConfiguration/<code>.xml`). Identities, names and signatures are synthetic.

/// A variant's identity.
#[derive(Clone, Debug)]
pub struct Identity<'a> {
    /// `TypeDesignator`.
    pub type_designator: &'a str,
    /// `ProductCode`.
    pub product_code: &'a str,
    /// `VariantGroup`.
    pub group: &'a str,
    /// `SwVersion`.
    pub sw: &'a str,
}

/// A listed file: its name, type, subtype and CRC-32 (none for a signature file).
#[derive(Clone, Debug)]
pub struct File<'a> {
    /// `Name`.
    pub name: &'a str,
    /// `FileType`.
    pub file_type: &'a str,
    /// `FileSubType`.
    pub subtype: &'a str,
    /// `Crc`.
    pub crc: Option<u32>,
}

fn identification(id: &Identity<'_>) -> String {
    format!(
        "<VariantIdentification><Description>synthetic</Description><TypeDesignator>{}</TypeDesignator>\
<ProductCode>{}</ProductCode><VariantGroup>{}</VariantGroup></VariantIdentification><SwVersion>{}</SwVersion>\
<VariantVersion>001</VariantVersion>",
        id.type_designator, id.product_code, id.group, id.sw
    )
}

/// A VariantPackingList.
#[must_use]
pub fn vpl(id: &Identity<'_>, files: &[File<'_>]) -> Vec<u8> {
    let mut list = String::new();
    for f in files {
        list.push_str(&format!(
            "<File><Name>{}</Name><FileType>{}</FileType><FileSubType>{}</FileSubType><Signed>false</Signed>\
<Optional>false</Optional><EnableCRCVerification>true</EnableCRCVerification>{}</File>",
            f.name,
            f.file_type,
            f.subtype,
            f.crc.map(|c| format!("<Crc>{c:08x}</Crc>")).unwrap_or_default()
        ));
    }
    format!(
        "\u{FEFF}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<VariantPackingList xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
<Tracking><OriginalFileName>synthetic.vpl</OriginalFileName><TimeStamp>2009-06-29T10:00:00+00:00</TimeStamp>\
<Origin>synthetic</Origin></Tracking><Variant>{}<FileList>{list}</FileList></Variant></VariantPackingList>\r\n",
        identification(id)
    )
    .into_bytes()
}

/// A signature file: one signature of `len` bytes (hex) per signed file.
#[must_use]
pub fn signatures(files: &[&str], len: usize) -> Vec<u8> {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Signatures Version=\"1\">");
    for (i, f) in files.iter().enumerate() {
        let sig: String = (0..len).map(|k| format!("{:02X}", (k * 7 + i * 13) as u8)).collect();
        out.push_str(&format!(
            "<Signature><File>{f}</File><DigitalSignature>{sig}</DigitalSignature></Signature>"
        ));
    }
    out.push_str("</Signatures>\n");
    out.into_bytes()
}

/// A DCP's product configuration: the use cases, each with its `<Init>` platform.
#[must_use]
pub fn product_config(type_designator: &str, use_cases: &[(&str, &str)]) -> Vec<u8> {
    let mut out = format!(
        "<?xml version=\"1.0\"?><ProductConfiguration><ProductIdentification><TypeDesignator>{type_designator}\
</TypeDesignator></ProductIdentification>"
    );
    for (u, init) in use_cases {
        out.push_str(&format!(
            "<SwUpdate><UseCase>{u}</UseCase><FlashParameters><Init>{init}</Init></FlashParameters>\
<FlashMediaConfiguration><FlashMedia>Usb</FlashMedia></FlashMediaConfiguration><AllowSwDowngrade>true\
</AllowSwDowngrade></SwUpdate>"
        ));
    }
    out.push_str("</ProductConfiguration>");
    out.into_bytes()
}

/// A DCP's variant configuration.
#[must_use]
pub fn variant_config(id: &Identity<'_>, files: &[&str]) -> Vec<u8> {
    let list: String = files.iter().map(|f| format!("<File><Name>{f}</Name></File>")).collect();
    format!(
        "<?xml version=\"1.0\"?><VariantConfiguration><Variant>{}<FileList>{list}</FileList></Variant>\
</VariantConfiguration>",
        identification(id)
    )
    .into_bytes()
}
