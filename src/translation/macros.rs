//! The compiler checks the English format. Passing it through concat! also prevents Rust from
//! implicitly capturing a local that the caller forgot to supply for the translation.

/// Translate a literal, optionally filling named placeholders.
///
/// ```
/// use media_organizer::tr;
/// let name = "song.ogg";
/// assert_eq!(tr!("Reading {name}", name), "Reading song.ogg");
/// ```
/// ```compile_fail
/// use media_organizer::tr;
/// let name = "song.ogg";
/// tr!("Reading {name} in {folder}", folder = "Music");
/// ```
#[macro_export]
macro_rules! tr {
    ($text:literal $(, $name:ident $(= $value:expr)?)* $(,)?) => {
        $crate::tr_in!("", $text $(, $name $(= $value)?)*)
    };
}

/// Translate a word or phrase that has more than one meaning.
#[macro_export]
macro_rules! tr_in {
    ($context:literal, $text:literal $(,)?) => {{
        if false { let _ = format_args!(concat!($text)); }
        $crate::translation::lookup($context, $text, None, false)
    }};
    ($context:literal, $text:literal, $($name:ident $(= $value:expr)?),+ $(,)?) => {
        match ($(&$crate::tr_in!(@value $name $(= $value)?),)+) {
            ($($name,)+) => {
                if false { let _ = format_args!(concat!($text), $($name = $name),+); }
                $crate::translation::fill(
                    $crate::translation::lookup($context, $text, None, false),
                    &[$((stringify!($name), $name)),+],
                )
            }
        }
    };
    (@value $name:ident) => { $name };
    (@value $name:ident = $value:expr) => { $value };
}

/// Choose between one and many by the first value, which both English texts must name.
/// English and Swedish have the same two forms.
///
/// ```compile_fail
/// use media_organizer::tr_count;
/// tr_count!("{n} file", "{m} files", n = 2);
/// ```
#[macro_export]
macro_rules! tr_count {
    ($one:literal, $many:literal, $count:ident $(= $number:expr)? $(, $name:ident $(= $value:expr)?)* $(,)?) => {
        match (&$crate::tr_in!(@value $count $(= $number)?), $(&$crate::tr_in!(@value $name $(= $value)?),)*) {
            ($count, $($name,)*) => {
                if false {
                    let _ = format_args!(concat!($one), $count = $count $(, $name = $name)*);
                    let _ = format_args!(concat!($many), $count = $count $(, $name = $name)*);
                }
                $crate::translation::fill(
                    $crate::translation::lookup("", $one, Some($many), *$count != 1),
                    &[(stringify!($count), $count) $(, (stringify!($name), $name))*],
                )
            }
        }
    };
}

/// Mark a constant for translation at the point of use with [`translation::find`](crate::translation::find).
#[macro_export]
macro_rules! tr_mark {
    ($text:literal $(,)?) => {{
        if false {
            let _ = format_args!(concat!($text));
        }
        $text
    }};
}
