//! A ZUGFeRD PDF: PDF/A-3 with the XML attached and named in the metadata.
//! Typst writes the PDF/A and the attachment; the Factur-X metadata, which it
//! cannot write, is added afterwards.

use konto_common::error::AppError;
use lopdf::{Document, Object};

/// The name the standard gives the attachment.
pub(crate) const FILE: &str = "factur-x.xml";

/// Typst code that attaches the XML passed to the compiler under `FILE`.
pub(crate) fn attach() -> String {
    format!(
        "\n#pdf.attach(\"{FILE}\", read(\"{FILE}\", encoding: none), relationship: \"alternative\", \
         mime-type: \"text/xml\", description: \"Factur-X / ZUGFeRD invoice\")\n"
    )
}

/// The Factur-X entries and the description of their schema that PDF/A wants.
fn metadata() -> String {
    let property = |name: &str, about: &str| {
        format!(
            "<rdf:li rdf:parseType=\"Resource\"><pdfaProperty:name>{name}</pdfaProperty:name>\
             <pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category>\
             <pdfaProperty:description>{about}</pdfaProperty:description></rdf:li>"
        )
    };
    format!(
        "<rdf:Description rdf:about=\"\" xmlns:fx=\"urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#\">\
         <fx:DocumentType>INVOICE</fx:DocumentType><fx:DocumentFileName>{FILE}</fx:DocumentFileName>\
         <fx:Version>1.0</fx:Version><fx:ConformanceLevel>EN 16931</fx:ConformanceLevel></rdf:Description>\
         <rdf:Description rdf:about=\"\" xmlns:pdfaExtension=\"http://www.aiim.org/pdfa/ns/extension/\" \
         xmlns:pdfaSchema=\"http://www.aiim.org/pdfa/ns/schema#\" xmlns:pdfaProperty=\"http://www.aiim.org/pdfa/ns/property#\">\
         <pdfaExtension:schemas><rdf:Bag><rdf:li rdf:parseType=\"Resource\">\
         <pdfaSchema:schema>Factur-X PDFA Extension Schema</pdfaSchema:schema>\
         <pdfaSchema:namespaceURI>urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#</pdfaSchema:namespaceURI>\
         <pdfaSchema:prefix>fx</pdfaSchema:prefix><pdfaSchema:property><rdf:Seq>{}{}{}{}</rdf:Seq></pdfaSchema:property>\
         </rdf:li></rdf:Bag></pdfaExtension:schemas></rdf:Description>",
        property("DocumentFileName", "name of the embedded XML invoice file"),
        property("DocumentType", "INVOICE"),
        property("Version", "version of the XML schema"),
        property("ConformanceLevel", "conformance level of the XML invoice"),
    )
}

pub(crate) fn add_metadata(pdf: &[u8]) -> Result<Vec<u8>, AppError> {
    let failed = |e: &dyn std::fmt::Display| AppError::Internal(format!("ZUGFeRD metadata: {e}"));
    let mut document = Document::load_mem(pdf).map_err(|e| failed(&e))?;
    let id = document.catalog().and_then(|c| c.get(b"Metadata")).and_then(Object::as_reference).map_err(|e| failed(&e))?;
    let stream = document.get_object_mut(id).and_then(Object::as_stream_mut).map_err(|e| failed(&e))?;
    let xmp = match stream.dict.has(b"Filter") {
        true => stream.decompressed_content().map_err(|e| failed(&e))?,
        false => stream.content.clone(),
    };
    let xmp = String::from_utf8(xmp).map_err(|e| failed(&e))?;
    let at = xmp.rfind("</rdf:RDF>").ok_or_else(|| failed(&"no RDF in the metadata"))?;
    stream.dict.remove(b"Filter");
    stream.set_plain_content(format!("{}{}{}", &xmp[..at], metadata(), &xmp[at..]).into_bytes());
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).map_err(|e| failed(&e))?;
    Ok(bytes)
}
