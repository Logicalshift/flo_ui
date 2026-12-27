use flo_binding::*;

use std::sync::*;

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

struct DummyReleasable;

impl Releasable for DummyReleasable {
    fn keep_alive(&mut self) { }
    fn done(&mut self) { }
}

struct DummyWatcher<TVal>(TVal);

impl<TVal: Clone> Watcher<TVal> for DummyWatcher<TVal> {
    fn get(&self) -> TVal {
        self.0.clone()
    }
}

impl<TVal> Changeable for BindingOrValue<TVal>
where 
    TVal: 'static + Clone + Send + PartialEq,
{
    fn when_changed(&self, what: Arc<dyn Notifiable>) -> Box<dyn Releasable> {
        match self {
            BindingOrValue::Binding(binding)    => binding.when_changed(what),
            BindingOrValue::ConstantValue(_)    => Box::new(DummyReleasable),
        }
    }
}

impl<TVal> Bound for BindingOrValue<TVal>
where 
    TVal: 'static + Clone + Send + Sync + PartialEq,
{
    type Value = TVal;

    fn get(&self) -> Self::Value {
        match self {
            BindingOrValue::Binding(binding)    => binding.get(),
            BindingOrValue::ConstantValue(val)  => val.clone(),
        }
    }

    fn watch(&self, what: Arc<dyn Notifiable>) -> Arc<dyn Watcher<Self::Value>> {
        match self {
            BindingOrValue::Binding(binding)    => binding.watch(what),
            BindingOrValue::ConstantValue(val)  => Arc::new(DummyWatcher(val.clone())),
        }
    }
}
