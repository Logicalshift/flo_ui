use flo_binding::*;

///
/// Represents a value that can be a binding (ie, can change) or which can be a constant value
///
/// As constant values don't have to be monitored, these require less resources than non-constant values.
///
#[derive(Clone)]
pub enum BindingOrValue<TVal> 
where 
    TVal: 'static + Clone + Send + PartialEq,
{
    ConstantValue(TVal),
    Binding(BindRef<TVal>),
}

impl<TVal> From<TVal> for BindingOrValue<TVal>
where 
    TVal: 'static + Clone + Send + PartialEq,
{
    #[inline]
    fn from(value: TVal) -> Self {
        BindingOrValue::ConstantValue(value)
    }
}

impl<TVal> From<Binding<TVal>> for BindingOrValue<TVal> 
where
    TVal: 'static + Clone + Send + PartialEq,
{
    #[inline]
    fn from(value: Binding<TVal>) -> Self {
        BindingOrValue::Binding(BindRef::from(value))
    }
}


impl<TVal> From<&Binding<TVal>> for BindingOrValue<TVal> 
where
    TVal: 'static + Clone + Send + PartialEq,
{
    #[inline]
    fn from(value: &Binding<TVal>) -> Self {
        BindingOrValue::Binding(BindRef::from(value))
    }
}

impl<TVal> From<BindRef<TVal>> for BindingOrValue<TVal> 
where
    TVal: 'static + Clone + Send + PartialEq,
{
    #[inline]
    fn from(value: BindRef<TVal>) -> Self {
        BindingOrValue::Binding(value)
    }
}

impl<TVal, TFn> From<ComputedBinding<TVal, TFn>> for BindingOrValue<TVal> 
where
    TVal:   'static + Clone + Send + PartialEq,
    TFn:    'static + Send + Sync + Fn() -> TVal,
{
    #[inline]
    fn from(value: ComputedBinding<TVal, TFn>) -> Self {
        BindingOrValue::Binding(BindRef::from(value))
    }
}
