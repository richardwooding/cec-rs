/// Defines an enum over one-byte protocol codes with a catch-all
/// `Other(u8)` variant, so that unknown codes survive decoding.
///
/// Equality and hashing go through the code, so `Other(c)` equals the named
/// variant for `c` if there is one; `from_code` never produces such an
/// `Other`.
macro_rules! code_enum {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $( $(#[$vmeta:meta])* $variant:ident = $code:literal => $label:literal, )*
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug)]
        #[non_exhaustive]
        $vis enum $name {
            $( $(#[$vmeta])* $variant, )*
            /// A code without a named variant.
            Other(u8),
        }

        impl $name {
            /// Every named variant, in code order (no `Other`).
            pub const ALL: &'static [Self] = &[ $( Self::$variant, )* ];

            /// Maps a wire code to a variant (`Other` for unnamed codes).
            pub const fn from_code(code: u8) -> Self {
                match code {
                    $( $code => Self::$variant, )*
                    other => Self::Other(other),
                }
            }

            /// The wire code.
            pub const fn code(self) -> u8 {
                match self {
                    $( Self::$variant => $code, )*
                    Self::Other(code) => code,
                }
            }

            /// The name from the CEC specification, or `None` for a code
            /// without a named variant.
            pub const fn name(self) -> Option<&'static str> {
                match Self::from_code(self.code()) {
                    $( Self::$variant => Some($label), )*
                    Self::Other(_) => None,
                }
            }
        }

        impl From<u8> for $name {
            fn from(code: u8) -> Self {
                Self::from_code(code)
            }
        }

        impl From<$name> for u8 {
            fn from(v: $name) -> u8 {
                v.code()
            }
        }

        impl PartialEq for $name {
            fn eq(&self, other: &Self) -> bool {
                self.code() == other.code()
            }
        }

        impl Eq for $name {}

        impl ::std::hash::Hash for $name {
            fn hash<H: ::std::hash::Hasher>(&self, state: &mut H) {
                self.code().hash(state);
            }
        }

        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                match self.name() {
                    Some(n) => f.write_str(n),
                    None => write!(f, concat!(stringify!($name), "(0x{:02x})"), self.code()),
                }
            }
        }
    };
}

pub(crate) use code_enum;
