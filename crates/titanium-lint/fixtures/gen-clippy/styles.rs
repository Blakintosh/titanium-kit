// A cut-down gpui-pre-macros styles.rs with the same shape: tables, the shared generators and entry-point macros.
// gen-clippy's unit tests multiply it out and compare with the names the real macros would write.

pub fn style_helpers(input: TokenStream) -> TokenStream {
    let methods = generate_methods();
    let output = quote! { #(#methods)* };
    output.into()
}

pub fn visibility_style_methods(input: TokenStream) -> TokenStream {
    let output = quote! {
        #visibility fn visible(mut self) -> Self { self }
        #visibility fn invisible(mut self) -> Self { self }
    };
    output.into()
}

pub fn padding_style_methods(input: TokenStream) -> TokenStream {
    let methods = generate_box_style_methods(padding_box_style_prefixes(), box_style_suffixes(), input.method_visibility);
    let output = quote! { #(#methods)* };
    output.into()
}

pub fn border_style_methods(input: TokenStream) -> TokenStream {
    let mut methods = Vec::new();
    for border_style_prefix in border_prefixes() {
        methods.push(generate_custom_value_setter(visibility.clone(), border_style_prefix.prefix, quote! { AbsoluteLength }, &border_style_prefix.fields, ""));
        for border_style_suffix in border_suffixes() {
            methods.push(generate_predefined_setter(visibility.clone(), border_style_prefix.prefix, border_style_suffix.suffix, &border_style_prefix.fields, &border_style_suffix.width_tokens, false, ""));
        }
    }
    let output = quote! {
        #visibility fn border_color<C>(mut self, border_color: C) -> Self { self }
        #(#methods)*
    };
    output.into()
}

fn generate_box_style_methods(prefixes: Vec<BoxStylePrefix>, suffixes: Vec<BoxStyleSuffix>, visibility: Visibility) -> Vec<TokenStream2> {
    for box_style_prefix in prefixes {
        for box_style_suffix in &suffixes {
            if box_style_suffix.suffix != "auto" || box_style_prefix.auto_allowed {}
        }
    }
}

fn generate_methods() -> Vec<TokenStream2> {
    let mut methods = generate_box_style_methods(box_prefixes(), box_style_suffixes(), visibility.clone());
    for corner_style_prefix in corner_prefixes() {
        methods.push(generate_custom_value_setter(visibility.clone(), corner_style_prefix.prefix, quote! { AbsoluteLength }, &corner_style_prefix.fields, ""));
        for corner_style_suffix in corner_suffixes() {
            methods.push(generate_predefined_setter(visibility.clone(), corner_style_prefix.prefix, corner_style_suffix.suffix, &corner_style_prefix.fields, &corner_style_suffix.radius_tokens, false, ""));
        }
    }
    methods
}

fn generate_predefined_setter(visibility: Visibility, name: &'static str, length: &'static str, negate: bool) -> TokenStream2 {
    let (negation_qualifier, negation_token) = if negate { ("_neg", quote! { - }) } else { ("", quote! {}) };
    let method_name = if length.is_empty() {
        format_ident!("{name}{negation_qualifier}")
    } else {
        format_ident!("{name}{negation_qualifier}_{length}")
    };
}

fn generate_custom_value_setter(visibility: Visibility, prefix: &str) -> TokenStream2 {}

fn padding_box_style_prefixes() -> Vec<BoxStylePrefix> {
    vec![BoxStylePrefix { prefix: "p", auto_allowed: false, fields: vec![], doc_string_prefix: "" }]
}

fn box_prefixes() -> Vec<BoxStylePrefix> {
    vec![
        BoxStylePrefix { prefix: "w", auto_allowed: true, fields: vec![], doc_string_prefix: "" },
        BoxStylePrefix { prefix: "gap", auto_allowed: false, fields: vec![], doc_string_prefix: "" },
    ]
}

fn box_style_suffixes() -> Vec<BoxStyleSuffix> {
    vec![
        BoxStyleSuffix { suffix: "0", length_tokens: quote! { px(0.) }, doc_string_suffix: "" },
        BoxStyleSuffix { suffix: "auto", length_tokens: quote! { auto() }, doc_string_suffix: "" },
        BoxStyleSuffix { suffix: "full", length_tokens: quote! { relative(1.) }, doc_string_suffix: "" },
    ]
}

fn corner_prefixes() -> Vec<CornerStylePrefix> {
    vec![CornerStylePrefix { prefix: "rounded", fields: vec![], doc_string_prefix: "" }]
}

fn corner_suffixes() -> Vec<CornerStyleSuffix> {
    vec![CornerStyleSuffix { suffix: "md", radius_tokens: quote! { rems(0.375) }, doc_string_suffix: "" }]
}

fn border_prefixes() -> Vec<BorderStylePrefix> {
    vec![BorderStylePrefix { prefix: "border", fields: vec![], doc_string_prefix: "" }]
}

fn border_suffixes() -> Vec<BorderStyleSuffix> {
    vec![BorderStyleSuffix { suffix: "1", width_tokens: quote! { px(1.) }, doc_string_suffix: "" }]
}
